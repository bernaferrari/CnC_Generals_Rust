impl GameLogic {
    /// C++ SpecialAbilityUpdate::continuePreparation. The target Drawable
    /// admits the pulse; the capturing ability retains its phase.
    pub(super) fn apply_capture_preparation_flash(
        &mut self,
        source_id: ObjectId,
        target_id: ObjectId,
        remaining_frames: u32,
        preparation_frames: u32,
        effects: &crate::game_logic::ScriptPresentationEffects<'_>,
    ) {
        if !self
            .objects
            .get(&target_id)
            .is_some_and(|target| self.receiving_drawable_available(target, effects))
        {
            return;
        }
        let edge = self.objects.get_mut(&source_id).is_some_and(|source| {
            crate::game_logic::host_hero_abilities::capture_preparation_flash_edge(
                &mut source.capture_flash_phase,
                remaining_frames,
                preparation_frames,
            )
        });
        if !edge {
            return;
        }
        let Some(source) = self.objects.get(&source_id) else {
            return;
        };
        let saturation = self
            .world_services
            .common()
            .system
            .runtime_global_data
            .read()
            .selection_flash_saturation_factor;
        let color = crate::game_logic::host_hero_abilities::saturate_selection_flash_rgb(
            self.indicator_color_rgb(source),
            saturation,
        );
        self.flash_with_timer_cue(target_id, color, |misc| &misc.defector_timer_tick_sound);
    }

    /// C++ `OpenContain::onCollide` (`OpenContain.cpp:777-814`): when a unit
    /// whose `getEnterTarget` is this container arrives, eject every rider
    /// whose controlling player differs. `KINDOF_STEALTH_GARRISON` riders are
    /// `markAsDetected` so they do not stay cloaked after the kick-out.
    pub(super) fn eject_foreign_occupants_on_enter(
        &mut self,
        container_id: ObjectId,
        entering_id: ObjectId,
    ) -> generals_sim::GameLogicResult<()> {
        self.eject_foreign_occupants_on_enter_with_effects(
            container_id,
            entering_id,
            &mut Default::default(),
        )
    }
    pub(super) fn eject_foreign_occupants_on_enter_with_effects(
        &mut self,
        container_id: ObjectId,
        entering_id: ObjectId,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        if self.objects.get(&container_id).is_some_and(|container| {
            container.thing().template.contain_module.kind == crate::game_logic::ContainModuleKind::RailedTransport
        }) {
            self.kick_other_controller_occupants_for_enter_with_effects(container_id, entering_id, effects)?;
            return Ok(());
        }
        let Some(enterer) = self.objects.get(&entering_id) else {
            return Ok(());
        };
        let enterer_owner = enterer.owner_player_id;
        let enterer_team = enterer.team;
        let Some((position, occupants)) = self
            .objects
            .get(&container_id)
            .map(|container| (container.get_position(), container.contained_units()))
        else {
            return Ok(());
        };

        let mut kicked = Vec::new();
        for occupant_id in occupants {
            let Some(occupant) = self.objects.get(&occupant_id) else {
                continue;
            };
            let different_player = match (occupant.owner_player_id, enterer_owner) {
                (Some(a), Some(b)) => a != b,
                _ => occupant.team != enterer_team,
            };
            if !different_player {
                continue;
            }
            let stealth_garrison = occupant.is_kind_of(KindOf::StealthGarrison);
            kicked.push((occupant_id, stealth_garrison));
        }
        if kicked.is_empty() {
            return Ok(());
        }

        for (occupant_id, stealth_garrison) in kicked {
            self.remove_owned_occupant_with_bonus_callback(container_id, occupant_id, effects);
            self.unit_command_exit_drop_with_effects(occupant_id, position, effects)?;
            if stealth_garrison {
                if let Some(occupant) = self.objects.get_mut(&occupant_id) {
                    occupant.set_status_detected(true);
                }
            }
        }
        self.recalc_garrison_apparent_controller_with_effects(container_id, effects)?;
        Ok(())
    }

    /// C++ `GarrisonContain::removeAllContained(TRUE)` on a capture trigger.
    /// It exposes and ejects occupants; it does not kill them and it does not
    /// defect the garrisonable structure in that same ability use.
    pub(super) fn evacuate_garrison_for_capture(
        &mut self,
        structure_id: ObjectId,
    ) -> generals_sim::GameLogicResult<()> {
        self.evacuate_garrison_for_capture_with_effects(structure_id, &mut Default::default())
    }
    pub(super) fn evacuate_garrison_for_capture_with_effects(
        &mut self,
        structure_id: ObjectId,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        let Some((position, occupants)) = self
            .objects
            .get(&structure_id)
            .map(|structure| (structure.get_position(), structure.contained_units()))
        else {
            return Ok(());
        };


        for occupant_id in occupants {
            self.remove_owned_occupant_with_bonus_callback(structure_id, occupant_id, effects);
            let expose_stealth = self
                .objects
                .get(&occupant_id)
                .is_some_and(|occupant| occupant.status.stealthed);
            self.unit_command_exit_drop_with_effects(occupant_id, position, effects)?;
            if expose_stealth {
                if let Some(occupant) = self.objects.get_mut(&occupant_id) {
                    occupant.set_status_detected(true);
                }
            }
        }
        Ok(())
    }

    /// C++ `SpecialAbilityUpdate::startPreparation` for a capture power.
    /// Crucially, the real SpecialPower timer starts here—not when the player
    /// clicks a distant target. `consume_special_power_charge_for` supplies
    /// the existing per-ability timer and paused/disabled readiness gates.
    pub(super) fn start_capture_preparation(
        &mut self,
        object_id: ObjectId,
        target_id: ObjectId,
        power: crate::game_logic::CapturePowerKind,
        preparation_time_ms: u32,
    ) -> generals_sim::GameLogicResult<bool> {
        self.start_capture_preparation_with_effects(
            object_id,
            target_id,
            power,
            preparation_time_ms,
            &mut Default::default(),
        )
    }

    pub(super) fn start_capture_preparation_with_effects(
        &mut self,
        object_id: ObjectId,
        target_id: ObjectId,
        power: crate::game_logic::CapturePowerKind,
        preparation_time_ms: u32,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<bool> {
        let Some(power_type) = power.special_power_type() else {
            return Ok(false);
        };
        // Preserve the original capture source lookup before the trap can
        // detonate; a stale/reentrantly removed capturer must not trigger it.
        if !self.objects.contains_key(&object_id) {
            return Ok(false);
        }
        // C++ checks/detonates a hostile trap when preparation begins, before
        // it marks the SpecialPower as triggered or begins its progress bar.
        let trap_position = self
            .objects
            .get(&target_id)
            .map(|target| target.get_position());
        if let Some(trap_position) = trap_position {
            let target_is_trapped = self
                .objects
                .get(&target_id)
                .is_some_and(|target| target.status.booby_trapped);
            if target_is_trapped {
                self.detonate_booby_trap_at_with_effects(
                    target_id,
                    trap_position,
                    Some(object_id),
                    true,
                    false,
                    effects,
                )?;
            }
        }

        if !self.can_unit_capture_building(object_id, target_id, false)
            || !self.consume_special_power_charge_for(object_id, &power_type)
        {
            return Ok(false);
        }

        // C++ starts victim warning/infiltration exactly as the preparation
        // timer begins, giving the defender time to react before ownership
        // changes at trigger time.
        self.try_eva_building_being_stolen(target_id);
        self.try_infiltration_event(target_id);

        let Some(object) = self.objects.get_mut(&object_id) else {
            return Ok(false);
        };
        if !object.is_alive() {
            return Ok(false);
        }
        // C++ startPreparation calls aiIdle too (SpecialAbilityUpdate.cpp:1070).
        // A zero UnpackTime skips startFacing/unpacking, so clear its goal here.
        object.set_locomotor_goal_none();
        object.stop_moving(&mut crate::game_logic::ObjectAudio::queue(
            &mut self.queued_audio_events,
        ));
        object.set_ai_state(
            AIState::Capturing,
            self.frame,
            &mut crate::game_logic::ObjectAudio::queue(&mut self.queued_audio_events),
        );
        object.capture_channel = Some(crate::game_logic::CaptureChannelState::new(
            crate::game_logic::CaptureChannelPhase::Preparing,
            preparation_time_ms,
        ));
        object.set_status_using_ability(true);
        let infantry_flag = matches!(
            power,
            crate::game_logic::CapturePowerKind::Ranger
                | crate::game_logic::CapturePowerKind::RedGuard
                | crate::game_logic::CapturePowerKind::Rebel
        );
        let lotus = matches!(power, crate::game_logic::CapturePowerKind::BlackLotus);
        if infantry_flag {
            use crate::game_logic::host_enum_table_residual::{
                raising_flag_model_bit, unpacking_model_bit,
            };
            object.model_condition_bits &= !(1u128 << unpacking_model_bit());
            object.model_condition_bits |= 1u128 << raising_flag_model_bit();
        }
        let _ = object;
        if lotus {
            self.leftover_sa_set_pack_model(object_id, false, false, true);
            let prep_frames =
                crate::game_logic::host_hero_abilities::hero_ms_to_frames(preparation_time_ms)
                    .max(1);
            let _ = self.leftover_spawn_binary_data_stream_with_effects(
                object_id,
                target_id,
                prep_frames,
                crate::game_logic::host_hero_abilities::LOTUS_CAPTURE_SPECIAL_OBJECT,
                effects,
            );
            self.queue_object_named_audio(
                object_id,
                crate::game_logic::host_hero_abilities::LOTUS_PREP_SOUND_LOOP,
                140,
                true,
                false,
            );
        }
        // C++ startPreparation markSpecialPowerTriggered → ScriptEngine TRIGGERED.
        self.notify_script_engine_special_power_event_with_recipient(
            object_id,
            &power_type,
            true,
            false,
            effects.script_events,
        );
        Ok(true)
    }
}
