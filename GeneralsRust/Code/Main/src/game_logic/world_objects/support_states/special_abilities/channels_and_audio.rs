impl GameLogic {
    /// Cancel active ability channels when the current order replaces their AI state.
    pub(super) fn cancel_replaced_ability_channels(
        &mut self,
        object_id: ObjectId,
        ai_state: &AIState,
    ) {
        self.cancel_replaced_ability_channels_with_effects(
            object_id,
            ai_state,
            &mut Default::default(),
        )
    }

    pub(super) fn cancel_replaced_ability_channels_with_effects(
        &mut self,
        object_id: ObjectId,
        ai_state: &AIState,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) {
        if ai_state != &AIState::SpecialAbility {
            let leftover_channel = self.hero_abilities.leftover_channel(object_id).copied();
            let leftover_laser_persist = leftover_channel.is_some_and(|ch| {
                ch.kind == crate::game_logic::host_hero_abilities::LeftoverSaKind::LaserGuided
                    && ai_state == &AIState::Attacking
                    && self
                        .objects
                        .get(&object_id)
                        .is_some_and(|o| o.target == Some(ch.target_id))
            });
            if leftover_laser_persist {
                // C++ triggerAbilityEffect aiAttackObject(..., CMD_FROM_AI)
                // must not onExit the PersistentPrepTime channel.
            } else if leftover_channel.is_some()
                || self.pending_special_abilities.contains_key(&object_id)
                || self
                    .objects
                    .get(&object_id)
                    .is_some_and(|object| object.hacker_disable_channel.is_some())
            {
                // C++ SpecialAbilityUpdate::update returns immediately
                // when m_active is false. Aborting every ordinary object
                // cleared PACKING owned by other modules and scanned the
                // full world for special objects on every logic tick.
                self.pending_special_abilities.remove(&object_id);
                // An explicit replacement order must cancel an in-flight HDB
                // channel without overwriting that new order's target/state.
                // The normal packed completion path below remains responsible
                // for putting a completed channel back to Idle.
                if let Some(object) = self.objects.get_mut(&object_id) {
                    if object.hacker_disable_channel.is_some() {
                        object.hacker_disable_channel = None;
                        object.set_status_using_ability(false);
                    }
                }
                self.abort_leftover_sa_channel_on_new_order_with_effects(object_id, effects);
            }
        }
        // C++ SpecialAbilityUpdate::update: any non-AI command source
        // immediately onExit. Leftover capture must not keep
        // IS_USING_ABILITY / capture_channel after a player move.
        if ai_state != &AIState::Capturing {
            let has_capture = self
                .objects
                .get(&object_id)
                .is_some_and(|o| o.capture_channel.is_some());
            if has_capture {
                self.abort_capture_channel_on_new_order(object_id);
            }
        }
    }

    pub(super) fn abort_capture_channel(
        &mut self,
        object_id: ObjectId,
    ) -> generals_sim::GameLogicResult<()> {
        if let Some(object) = self.objects.get_mut(&object_id) {
            object.stop_moving(&mut crate::game_logic::ObjectAudio::queue(
                &mut self.queued_audio_events,
            ));
            object.ignored_obstacle_id = None;
            object.capture_channel = None;
            object.set_status_using_ability(false);
            object.clear_target(&mut crate::game_logic::ObjectAudio::queue(
                &mut self.queued_audio_events,
            ));
            clear_raising_flag_model(object);
        }
        self.stop_lotus_prep_sound_loop(object_id);
        self.leftover_sa_set_pack_model(object_id, false, false, false);
        // C++ shouldAbort: aiIdle(CMD_FROM_AI) then onExit. Pack-abort
        // without a replacement order must leave the source Idle.
        self.set_ai_state_decision_aware_for_ai(object_id, AIState::Idle)?;
        self.hero_abilities.clear_capture_flash(object_id);
        Ok(())
    }

    /// Complete C++ capture packing.  Ownership changes at the end of
    /// preparation, but the source remains busy until PackTime has elapsed.
    pub(super) fn finish_capture_channel(
        &mut self,
        object_id: ObjectId,
    ) -> generals_sim::GameLogicResult<()> {
        if let Some(object) = self.objects.get_mut(&object_id) {
            object.stop_moving(&mut crate::game_logic::ObjectAudio::queue(
                &mut self.queued_audio_events,
            ));
            object.ignored_obstacle_id = None;
            object.capture_channel = None;
            object.set_status_using_ability(false);
            object.clear_target(&mut crate::game_logic::ObjectAudio::queue(
                &mut self.queued_audio_events,
            ));
            clear_raising_flag_model(object);
        }
        self.stop_lotus_prep_sound_loop(object_id);
        self.leftover_sa_set_pack_model(object_id, false, false, false);
        // C++ handlePackingProcessing pack-complete → finishAbility → aiIdle.
        self.set_ai_state_decision_aware_for_ai(object_id, AIState::Idle)?;
        self.hero_abilities.clear_capture_flash(object_id);
        Ok(())
    }

    /// C++ `onExit` when a player/script order replaces capture.
    /// Do not stop a newly issued move — only drop the stale channel.
    pub(super) fn abort_capture_channel_on_new_order(&mut self, object_id: ObjectId) {
        if let Some(object) = self.objects.get_mut(&object_id) {
            object.capture_channel = None;
            object.set_status_using_ability(false);
            clear_raising_flag_model(object);
        }
        self.stop_lotus_prep_sound_loop(object_id);
        self.leftover_sa_set_pack_model(object_id, false, false, false);
        self.hero_abilities.clear_capture_flash(object_id);
    }

    /// C++ `SpecialAbilityUpdate::triggerAbilityEffect` AwardXPForTriggering
    /// (`SpecialAbilityUpdate.cpp:1248-1253`) plus skill-points fallback
    /// (`:1256-1264`). SkillPointsForTriggering defaults to -1, so retail
    /// uses the same AwardXP integer.
    pub(super) fn award_ability_trigger_experience(&mut self, object_id: ObjectId, award_xp: i32) {
        if award_xp <= 0 {
            return;
        }
        let (owner_player_id, team) = match self.objects.get(&object_id) {
            Some(object) => (object.owner_player_id, object.team),
            None => return,
        };
        self.award_experience(object_id, award_xp as f32);
        let player_id = owner_player_id.or_else(|| self.player_id_for_team(team));
        if let Some(id) = player_id {
            let _ = self.add_player_skill_points(id, award_xp);
        }
    }

    /// Retail Object INI `AwardXPForTriggering` for the four capture powers.
    pub(super) fn award_xp_for_capture_trigger(kind: crate::game_logic::CapturePowerKind) -> i32 {
        use crate::game_logic::CapturePowerKind;
        match kind {
            CapturePowerKind::Ranger | CapturePowerKind::RedGuard => {
                crate::game_logic::host_structure_economy_residual::CAPTURE_AWARD_XP as i32
            }
            CapturePowerKind::Rebel => {
                crate::game_logic::host_gla_rebel::REBEL_CAPTURE_AWARD_XP as i32
            }
            CapturePowerKind::BlackLotus => {
                crate::game_logic::host_hero_abilities::LOTUS_CAPTURE_AWARD_XP as i32
            }
            CapturePowerKind::None => 0,
        }
    }

    pub(super) fn leftover_sa_kind(
        ability: PendingSpecialAbility,
    ) -> Option<crate::game_logic::host_hero_abilities::LeftoverSaKind> {
        use crate::game_logic::host_hero_abilities::LeftoverSaKind;
        match ability {
            PendingSpecialAbility::StealCashHack { .. } => Some(LeftoverSaKind::StealCash),
            PendingSpecialAbility::DisableVehicleHack { .. } => {
                Some(LeftoverSaKind::DisableVehicle)
            }
            PendingSpecialAbility::PlantTimedDemoCharge { .. } => Some(LeftoverSaKind::PlantTimed),
            PendingSpecialAbility::PlantRemoteDemoCharge { .. } => {
                Some(LeftoverSaKind::PlantRemote)
            }
            _ => None,
        }
    }

    pub(super) fn leftover_timings_for(
        &self,
        object_id: ObjectId,
        kind: crate::game_logic::host_hero_abilities::LeftoverSaKind,
    ) -> (
        crate::game_logic::host_hero_abilities::LeftoverSaTimings,
        f32,
    ) {
        use crate::game_logic::host_hero_abilities::{LeftoverSaKind, leftover_sa_timings};
        let mut timings = leftover_sa_timings(kind);
        let mut variation = 0.0;
        if matches!(
            kind,
            LeftoverSaKind::PlantTimed | LeftoverSaKind::PlantRemote
        ) {
            let meta = self.objects.get(&object_id).and_then(|object| {
                if matches!(kind, LeftoverSaKind::PlantTimed) {
                    object.thing().template.charge_plant_ability_for_timed()
                } else {
                    object.thing().template.charge_plant_ability_for_remote()
                }
            });
            if let Some(meta) = meta {
                timings.unpack_ms = meta.unpack_time_ms;
                timings.pack_ms = meta.pack_time_ms;
                timings.flee_range = meta.flee_range_after_completion;
                timings.flip_after_unpack = meta.flip_object_after_unpacking;
                variation = meta.pack_unpack_variation_factor;
            } else {
                // C++ skips unpack/flee when the module is absent / UnpackTime is 0.
                timings.unpack_ms = 0;
                timings.pack_ms = 0;
                timings.flee_range = 0.0;
                timings.flip_after_unpack = false;
            }
        }
        (timings, variation)
    }

    pub(crate) fn leftover_sa_exclusive_pending(ability: PendingSpecialAbility) -> bool {
        matches!(
            ability,
            PendingSpecialAbility::StealCashHack { .. }
                | PendingSpecialAbility::DisableVehicleHack { .. }
                | PendingSpecialAbility::PlantTimedDemoCharge { .. }
                | PendingSpecialAbility::PlantRemoteDemoCharge { .. }
                | PendingSpecialAbility::PlantBoobyTrap { .. }
        )
    }

    pub(crate) fn leftover_sa_target_is_ally(
        &self,
        object_id: ObjectId,
        target_id: ObjectId,
    ) -> bool {
        use game_engine::common::game_common::Relationship;
        let Some(source) = self.objects.get(&object_id) else {
            return false;
        };
        let Some(target) = self.objects.get(&target_id) else {
            return false;
        };
        matches!(
            self.object_relationship(source, target),
            Relationship::Allies
        )
    }

    fn leftover_sa_target_stealthed_undetected(&self, target_id: ObjectId) -> bool {
        self.objects
            .get(&target_id)
            .is_some_and(|target| target.status.stealthed && !target.status.detected)
    }

    fn leftover_sa_within_abort_range(
        &self,
        object_id: ObjectId,
        target_id: ObjectId,
        abort_range: f32,
    ) -> bool {
        const HUGE: f32 = 10_000_000.0;
        if !abort_range.is_finite() || abort_range >= HUGE {
            return true;
        }
        let Some(source) = self.objects.get(&object_id) else {
            return false;
        };
        let Some(target) = self.objects.get(&target_id) else {
            return false;
        };
        let edge = crate::game_logic::host_hero_abilities::leftover_bounding_sphere_2d(
            source.get_position(),
            source.selection_radius,
            target.get_position(),
            target.selection_radius,
        );
        crate::game_logic::host_hero_abilities::leftover_within_abort_range(edge, abort_range)
    }

    fn leftover_sa_should_abort_prep(
        &self,
        object_id: ObjectId,
        target_id: ObjectId,
        kind: crate::game_logic::host_hero_abilities::LeftoverSaKind,
        abort_range: f32,
    ) -> bool {
        use crate::game_logic::host_hero_abilities::LeftoverSaKind;
        let Some(target) = self.objects.get(&target_id) else {
            return true;
        };
        if !target.is_alive() || target.status.destroyed {
            return true;
        }
        if !self.leftover_sa_within_abort_range(object_id, target_id, abort_range) {
            return true;
        }
        let stealthed = self.leftover_sa_target_stealthed_undetected(target_id);
        match kind {
            LeftoverSaKind::StealCash | LeftoverSaKind::DisableVehicle => {
                stealthed || self.leftover_sa_target_is_ally(object_id, target_id)
            }
            LeftoverSaKind::PlantTimed | LeftoverSaKind::PlantRemote => stealthed,
            LeftoverSaKind::LaserGuided => {
                // C++ continuePreparation: ALLIES ("captured by a colleague") ends the laser.
                self.leftover_sa_target_is_ally(object_id, target_id)
            }
        }
    }

    pub(crate) fn leftover_sa_set_pack_model(
        &mut self,
        object_id: ObjectId,
        unpacking: bool,
        packing: bool,
        firing_a: bool,
    ) {
        use crate::game_logic::host_enum_table_residual::{
            firing_a_model_bit, packing_model_bit, raising_flag_model_bit, unpacking_model_bit,
        };
        let Some(object) = self.objects.get_mut(&object_id) else {
            return;
        };
        let before = object.model_condition_bits;
        object.model_condition_bits &= !(1u128 << unpacking_model_bit());
        object.model_condition_bits &= !(1u128 << packing_model_bit());
        object.model_condition_bits &= !(1u128 << firing_a_model_bit());
        // C++ startPacking/onExit always clear RAISING_FLAG.
        object.model_condition_bits &= !(1u128 << raising_flag_model_bit());
        if unpacking {
            object.model_condition_bits |= 1u128 << unpacking_model_bit();
        }
        if packing {
            object.model_condition_bits |= 1u128 << packing_model_bit();
        }
        if firing_a {
            object.model_condition_bits |= 1u128 << firing_a_model_bit();
        }
        if object.model_condition_bits != before {}
    }

    fn leftover_sa_queue_pack_unpack_sound(
        &mut self,
        object_id: ObjectId,
        kind: crate::game_logic::host_hero_abilities::LeftoverSaKind,
        packing: bool,
    ) {
        use crate::game_logic::host_hero_abilities::LeftoverSaKind;
        if !matches!(
            kind,
            LeftoverSaKind::StealCash | LeftoverSaKind::DisableVehicle
        ) {
            return;
        }
        let name = if packing {
            crate::game_logic::host_hero_abilities::LOTUS_PACK_SOUND
        } else {
            crate::game_logic::host_hero_abilities::LOTUS_UNPACK_SOUND
        };
        self.queue_audio_event(
            AudioEventRequest::new(name)
                .with_object(object_id)
                .with_priority(150),
        );
    }

    /// C++ `triggerAbilityEffect` TheAudio add of INI `TriggerSound`
    /// (`SpecialAbilityUpdate.cpp:1267-1269`; leftover
    /// `special_ability_update.rs:1196-1204`) with the source object ID.
    fn leftover_sa_play_trigger_sound(&mut self, object_id: ObjectId, name: &str) {
        if name.is_empty() {
            return;
        }
        // Leftover `special_ability_update.rs:1196-1204` TheAudio add with object ID.
        // Live drain (`play_sound_through_the_audio_at`) is leftover TheAudio add.
        self.queue_object_named_audio(object_id, name, 160, false, false);
    }

    pub(super) fn leftover_sa_queue_trigger_sound(
        &mut self,
        object_id: ObjectId,
        kind: crate::game_logic::host_hero_abilities::LeftoverSaKind,
    ) {
        let authored = self
            .objects
            .get(&object_id)
            .and_then(|object| object.thing().template.leftover_sa_trigger_sound.clone())
            .filter(|name| !name.is_empty());
        let name = authored.or_else(|| {
            crate::game_logic::host_hero_abilities::leftover_sa_trigger_sound(kind)
                .map(str::to_string)
        });
        let Some(name) = name else {
            return;
        };
        self.leftover_sa_play_trigger_sound(object_id, &name);
    }

    /// C++ `SpecialAbilityUpdate` PackSound / UnpackSound / PrepSoundLoop.
    fn queue_object_named_audio(
        &mut self,
        object_id: ObjectId,
        name: &str,
        priority: u8,
        looping: bool,
        stop: bool,
    ) {
        if name.is_empty() {
            return;
        }
        let mut req = AudioEventRequest::new(name)
            .with_object(object_id)
            .with_priority(priority);
        if stop {
            req = req.stopping();
        } else if looping {
            req = req.looping();
        }
        self.queue_audio_event(req);
    }

    fn queue_hacker_disable_pack_unpack_sound(&mut self, object_id: ObjectId, packing: bool) {
        let name = if packing {
            crate::game_logic::host_hacker_disable::HACKER_DISABLE_PACK_SOUND
        } else {
            crate::game_logic::host_hacker_disable::HACKER_DISABLE_UNPACK_SOUND
        };
        self.queue_object_named_audio(object_id, name, 150, false, false);
    }

    fn queue_hacker_disable_prep_sound_loop(&mut self, object_id: ObjectId) {
        self.queue_object_named_audio(
            object_id,
            crate::game_logic::host_hacker_disable::HACKER_DISABLE_PREP_SOUND_LOOP,
            140,
            true,
            false,
        );
    }

    fn stop_hacker_disable_prep_sound_loop(&mut self, object_id: ObjectId) {
        self.queue_object_named_audio(
            object_id,
            crate::game_logic::host_hacker_disable::HACKER_DISABLE_PREP_SOUND_LOOP,
            140,
            false,
            true,
        );
    }

    fn stop_lotus_prep_sound_loop(&mut self, object_id: ObjectId) {
        self.queue_object_named_audio(
            object_id,
            crate::game_logic::host_hero_abilities::LOTUS_PREP_SOUND_LOOP,
            140,
            false,
            true,
        );
    }

    /// C++ `SpecialAbilityUpdate::startUnpacking` / `startPacking` audio.
    /// Authored PackSound/UnpackSound first; Lotus falls back to retail
    /// `BlackLotusPack` / `BlackLotusUnpack` when the module omitted them.
    fn queue_capture_pack_unpack_sound(
        &mut self,
        object_id: ObjectId,
        power: crate::game_logic::CapturePowerKind,
        packing: bool,
    ) {
        let authored = self.objects.get(&object_id).and_then(|object| {
            if packing {
                object.thing().template.capture_pack_sound.clone()
            } else {
                object.thing().template.capture_unpack_sound.clone()
            }
        });
        let name = authored.or_else(|| {
            if matches!(power, crate::game_logic::CapturePowerKind::BlackLotus) {
                Some(if packing {
                    crate::game_logic::host_hero_abilities::LOTUS_PACK_SOUND.to_string()
                } else {
                    crate::game_logic::host_hero_abilities::LOTUS_UNPACK_SOUND.to_string()
                })
            } else {
                None
            }
        });
        let Some(name) = name.filter(|name| !name.is_empty()) else {
            return;
        };
        self.queue_audio_event(
            AudioEventRequest::new(&name)
                .with_object(object_id)
                .with_priority(150),
        );
    }

    /// C++ `triggerAbilityEffect` INI `TriggerSound` on the capturer.
    /// Authored first; Lotus falls back to retail `BlackLotusTrigger`.
    pub(super) fn queue_capture_trigger_sound(
        &mut self,
        object_id: ObjectId,
        power: crate::game_logic::CapturePowerKind,
    ) {
        let authored = self
            .objects
            .get(&object_id)
            .and_then(|object| object.thing().template.capture_trigger_sound.clone())
            .filter(|name| !name.is_empty());
        let name = authored.or_else(|| {
            if matches!(power, crate::game_logic::CapturePowerKind::BlackLotus) {
                Some(crate::game_logic::host_hero_abilities::LOTUS_TRIGGER_SOUND.to_string())
            } else {
                None
            }
        });
        let Some(name) = name else {
            return;
        };
        self.leftover_sa_play_trigger_sound(object_id, &name);
    }

    /// C++ `startPacking(success)` VoiceCaptureBuildingComplete / VoiceTaskComplete.
    /// Never queues the slot token; skip when the authored event is empty.
    fn queue_capture_task_complete_voice(
        &mut self,
        object_id: ObjectId,
        power: crate::game_logic::CapturePowerKind,
    ) {
        let Some(object) = self.objects.get(&object_id) else {
            return;
        };
        let event = match power {
            crate::game_logic::CapturePowerKind::BlackLotus => {
                crate::game_logic::audio_dispatch_impl::resolve_receiving_per_unit_sound(
                    object.get_template(),
                    "VoiceCaptureBuildingComplete",
                )
            }
            _ => crate::game_logic::audio_dispatch_impl::resolve_receiving_unit_voice(
                object.get_template(),
                crate::game_logic::audio_dispatch_impl::UnitVoiceSlot::TaskComplete,
            ),
        };
        let Some(event) = event else {
            return;
        };
        self.queue_audio_event(
            AudioEventRequest::new(&event)
                .with_object(object_id)
                .with_priority(150),
        );
    }

    /// C++ `startUnpacking`: UNPACKING + UnpackSound.
    pub(super) fn begin_capture_unpacking_pose(
        &mut self,
        object_id: ObjectId,
        power: crate::game_logic::CapturePowerKind,
    ) {
        if let Some(object) = self.objects.get_mut(&object_id) {
            // C++ startFacing calls aiIdle, whose onEnter clears the
            // locomotor goal (AIStates.cpp:1361). Clearing only the path
            // leaves isMoving true and aborts capture on the next update.
            object.set_locomotor_goal_none();
            object.stop_moving(&mut crate::game_logic::ObjectAudio::queue(
                &mut self.queued_audio_events,
            ));
        }
        self.leftover_sa_set_pack_model(object_id, true, false, false);
        self.queue_capture_pack_unpack_sound(object_id, power, false);
    }

    /// C++ `startPacking(success)`: PACKING + PackSound + VoiceTaskComplete.
    pub(super) fn begin_capture_packing_pose(
        &mut self,
        object_id: ObjectId,
        power: crate::game_logic::CapturePowerKind,
        success: bool,
    ) {
        self.stop_lotus_prep_sound_loop(object_id);
        self.leftover_sa_set_pack_model(object_id, false, true, false);
        self.queue_capture_pack_unpack_sound(object_id, power, true);
        if success {
            self.queue_capture_task_complete_voice(object_id, power);
        }
    }

    fn leftover_sa_flip_orientation(&mut self, object_id: ObjectId) {
        if let Some(object) = self.objects.get_mut(&object_id) {
            object.set_orientation_with_partition_owner(
                object.get_orientation() + std::f32::consts::PI,
                &mut self.partition_manager,
            );
        }
    }

    fn leftover_sa_consume_prep_charge(
        &mut self,
        object_id: ObjectId,
        kind: crate::game_logic::host_hero_abilities::LeftoverSaKind,
    ) -> bool {
        use crate::command_system::SpecialPowerType;
        use crate::game_logic::host_hero_abilities::LeftoverSaKind;
        let required = match kind {
            LeftoverSaKind::StealCash => Some(SpecialPowerType::BlackLotusStealCash),
            LeftoverSaKind::DisableVehicle => Some(SpecialPowerType::BlackLotusDisableVehicle),
            LeftoverSaKind::PlantTimed
                if self.objects.get(&object_id).is_some_and(|object| {
                    crate::game_logic::host_tank_hunter::is_tank_hunter_template(&object.template_name)
                }) =>
            {
                Some(SpecialPowerType::TankHunterTnt)
            }
            _ => None,
        };
        if let Some(power) = required {
            return self.consume_special_power_charge_for(object_id, &power);
        }
        let candidates: &[SpecialPowerType] = match kind {
            LeftoverSaKind::PlantTimed => &[
                SpecialPowerType::BurtonTimedCharges,
                SpecialPowerType::DemoRebelTimedCharges,
                SpecialPowerType::DemoKellTimedCharges,
                SpecialPowerType::DemoKellStickyCharges,
                SpecialPowerType::BattleBusDemoTrapRollout,
            ],
            LeftoverSaKind::PlantRemote => &[
                SpecialPowerType::BurtonRemoteCharges,
                SpecialPowerType::DemoKellRemoteCharges,
            ],
            _ => return true,
        };
        let Some(power) = self.objects.get(&object_id).and_then(|object| {
            candidates
                .iter()
                .find(|power| {
                    object
                        .thing()
                        .template
                        .special_power_module_for_command(power)
                        .is_some()
                })
                .cloned()
        }) else {
            return true;
        };
        self.consume_special_power_charge_for(object_id, &power)
    }

    /// C++ `SpecialAbilityUpdate::startPreparation` → `markSpecialPowerTriggered(NULL)`
    /// → `aboutToDoSpecialPower` ScriptEngine TRIGGERED (not COMPLETED).
    pub(crate) fn leftover_sa_notify_start_preparation(
        &self,
        object_id: ObjectId,
        kind: crate::game_logic::host_hero_abilities::LeftoverSaKind,
    ) {
        self.leftover_sa_notify_start_preparation_with_recipient(object_id, kind, None)
    }
    pub(crate) fn leftover_sa_notify_start_preparation_with_recipient(
        &self,
        object_id: ObjectId,
        kind: crate::game_logic::host_hero_abilities::LeftoverSaKind,
        recipient: Option<crate::game_logic::ScriptExecution<'_>>,
    ) {
        use crate::command_system::SpecialPowerType;
        use crate::game_logic::host_hero_abilities::LeftoverSaKind;
        let candidates: &[SpecialPowerType] = match kind {
            LeftoverSaKind::StealCash => &[SpecialPowerType::BlackLotusStealCash],
            LeftoverSaKind::DisableVehicle => &[SpecialPowerType::BlackLotusDisableVehicle],
            LeftoverSaKind::PlantTimed => &[
                SpecialPowerType::TankHunterTnt,
                SpecialPowerType::BurtonTimedCharges,
                SpecialPowerType::DemoRebelTimedCharges,
                SpecialPowerType::DemoKellTimedCharges,
                SpecialPowerType::DemoKellStickyCharges,
                SpecialPowerType::BattleBusDemoTrapRollout,
            ],
            LeftoverSaKind::PlantRemote => &[
                SpecialPowerType::BurtonRemoteCharges,
                SpecialPowerType::DemoKellRemoteCharges,
            ],
            LeftoverSaKind::LaserGuided => &[
                SpecialPowerType::MissileDefenderLaserGuided,
                SpecialPowerType::LaserGuidedHowitzer,
            ],
        };
        let power = self
            .objects
            .get(&object_id)
            .and_then(|object| {
                candidates
                    .iter()
                    .find(|power| {
                        object
                            .thing()
                            .template
                            .special_power_module_for_command(power)
                            .is_some()
                            || object.special_power_cooldowns.contains_key(*power)
                    })
                    .cloned()
            })
            .or_else(|| candidates.first().cloned());
        if let Some(power) = power {
            self.notify_script_engine_special_power_event_with_recipient(
                object_id, &power, true, false, recipient,
            );
        }
    }

    fn leftover_begin_unpacking(
        &mut self,
        object_id: ObjectId,
        target_id: ObjectId,
        kind: crate::game_logic::host_hero_abilities::LeftoverSaKind,
        unpack_ms: u32,
    ) {
        use crate::game_logic::host_hero_abilities::{LeftoverSaChannel, LeftoverSaPhase};
        self.leftover_sa_set_pack_model(object_id, true, false, false);
        self.leftover_sa_queue_pack_unpack_sound(object_id, kind, false);
        self.hero_abilities.set_leftover_channel(
            object_id,
            LeftoverSaChannel::new(kind, target_id, LeftoverSaPhase::Unpacking, unpack_ms),
        );
    }

    fn leftover_finish_unpack(
        &mut self,
        object_id: ObjectId,
        timings: &crate::game_logic::host_hero_abilities::LeftoverSaTimings,
    ) {
        self.leftover_sa_set_pack_model(object_id, false, false, false);
        if timings.flip_after_unpack {
            self.leftover_sa_flip_orientation(object_id);
        }
    }

    fn leftover_reset_laser_primary(&mut self, object_id: ObjectId) {
        if let Some(object) = self.objects.get_mut(&object_id) {
            let _ = object.set_weapon_lock(0, crate::game_logic::WeaponLockType::LockedTemporarily);
        }
    }

    pub(crate) fn abort_leftover_sa_channel_on_new_order(&mut self, object_id: ObjectId) {
        self.abort_leftover_sa_channel_on_new_order_with_effects(object_id, &mut Default::default())
    }

    pub(crate) fn abort_leftover_sa_channel_on_new_order_with_effects(
        &mut self,
        object_id: ObjectId,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) {
        self.stop_lotus_prep_sound_loop(object_id);
        self.leftover_kill_special_objects_with_effects(object_id, effects);
        self.hero_abilities.take_leftover_channel(object_id);
        self.leftover_sa_set_pack_model(object_id, false, false, false);
        if let Some(object) = self.objects.get_mut(&object_id) {
            object.set_status_using_ability(false);
        }
    }

    /// C++ `SpecialAbilityUpdate::isWithinStartAbilityRange`: 2D bounding
    /// sphere vs full StartAbilityRange, then if `ApproachRequiresLOS`
    /// (default TRUE) LOS-iterate the undersized envelope.
    pub(super) fn leftover_sa_within_start_range(
        &self,
        source_id: ObjectId,
        target_id: ObjectId,
        start_range: f32,
    ) -> bool {
        let Some(source) = self.objects.get(&source_id) else {
            return false;
        };
        let Some(target) = self.objects.get(&target_id) else {
            return false;
        };
        let edge = crate::game_logic::host_hero_abilities::leftover_bounding_sphere_2d(
            source.get_position(),
            source.selection_radius,
            target.get_position(),
            target.selection_radius,
        );
        if !crate::game_logic::host_hero_abilities::leftover_within_start_ability_range(
            edge,
            start_range,
        ) {
            return false;
        }
        if !crate::game_logic::host_hero_abilities::leftover_sa_approach_requires_los() {
            return true;
        }
        if edge > crate::game_logic::host_hero_abilities::leftover_sa_los_iterate_range(start_range)
        {
            return false;
        }
        self.leftover_sa_has_los(source_id, target_id)
    }
}
