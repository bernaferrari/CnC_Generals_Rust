//! `JetAIUpdate` per-frame ticks, audio hooks, pause-before-takeoff, and dead-airfield circling.

use super::*;

impl GameLogic {
    #[cfg(test)]
    /// Update combat for all objects.
    ///
    /// Fail-closed residual: uses secondary when present and selected by
    /// `Object::select_combat_weapon_slot` (prefer secondary vs structures when
    /// secondary damage is better; alternate secondary when primary not ready).
    /// Not full C++ AutoChoose / PreferredAgainst matrices.
    ///
    /// `pub(crate)` so residual/unit tests can exercise the fire path directly.
    /// C++ JetAIUpdate RETURN_TO_BASE: rearm empty jet weapons at
    /// a source-authored ParkingPlaceBehavior airfield.  Fail-closed versus
    /// unsupported parking/taxi matrices.
    /// C++ JetOrHeliCirclingDeadAirfieldState residual for all empty RTB jets.
    pub(crate) fn tick_out_of_ammo_jet_damage(&mut self) -> generals_sim::GameLogicResult<()> {
        self.tick_out_of_ammo_jet_damage_with_effects(
            &mut crate::game_logic::ScriptPresentationEffects::default(),
        )
    }

    pub(crate) fn tick_out_of_ammo_jet_damage_with_effects(
        &mut self,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        self.tick_jet_ai_update_all_with_effects(presentation_effects)?;
        let ids: Vec<ObjectId> = self
            .objects
            .registered()
            .filter(|(_, o)| {
                o.is_alive()
                    && (o.is_kind_of(KindOf::Aircraft) || o.identity.object_type == ObjectType::Aircraft)
                    && (o.aircraft.flights.return_to_base_requested
                        || o.jet_circling_dead_airfield()
                        || (o.is_out_of_special_reload_ammo(self.timing.frame) && Self::jet_is_idle_for_rtb(o)))
            })
            .map(|(id, _)| *id)
            .collect();
        for id in ids {
            self.snapshot_jet_producer_location(id);
            let circling = self
                .objects
                .get(&id)
                .is_some_and(Object::jet_circling_dead_airfield);
            if !circling && self.try_return_to_base_rearm_with_effects(id, presentation_effects) {
                if let Some(jet) = self.objects.get_mut(&id) {
                    jet.leave_circling_dead_airfield();
                }
                continue;
            }
            if self.objects.get(&id).is_some_and(|jet| {
                !matches!(
                    jet.retained_ai_root_state(),
                    AIState::JetReturnToDeadAirfield | AIState::JetCirclingDeadAirfield
                )
            }) {
                let _ = self.enter_jet_dead_airfield_return_owned(id);
            }
            self.tick_return_or_circle_dead_airfield_with_effects(id, presentation_effects)?;
        }

        Ok(())
    }

    fn jet_is_idle_for_rtb(o: &Object) -> bool {
        matches!(o.ai_state(), AIState::Idle)
            && o.targeting.target.is_none()
            && !o.is_hunting()
            && o.active_guard_position().is_none()
            && o.active_guard_target().is_none()
    }

    #[cfg(test)]
    /// C++ `JetAIUpdate::update` live-host.
    pub(crate) fn tick_jet_ai_update_all(&mut self) -> generals_sim::GameLogicResult<()> {
        self.tick_jet_ai_update_all_with_effects(&mut Default::default())
    }
    pub(crate) fn tick_jet_ai_update_all_with_effects(
        &mut self,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        use crate::game_logic::object::{HostJetPendingResume, JetAiTickAction};

        let now = self.timing.frame;
        let ids: Vec<ObjectId> = self
            .objects
            .registered()
            .filter(|(_, o)| {
                (o.is_alive()
                    && (o.is_kind_of(KindOf::Aircraft) || o.identity.object_type == ObjectType::Aircraft))
                    || o.aircraft.jet_ai.lockon_drawable_template.is_some()
            })
            .map(|(id, _)| *id)
            .collect();
        let mut transfers: Vec<ObjectId> = Vec::new();
        for id in ids {
            self.receiving_jet_producer_location_owned(id);
            let (action, lockon_tick) = {
                let Some(jet) = self.objects.get_mut(&id) else {
                    continue;
                };
                let action = jet.tick_jet_ai_update_in(now, self.rules.combat_rules.locomotor_definitions.receiving());
                let lockon_tick = jet.take_jet_lockon_tick();
                if jet.jet_should_transfer_runway(now) {
                    transfers.push(id);
                }
                (action, lockon_tick)
            };
            self.prune_jet_targeters(id);
            if self
                .objects
                .get(&id)
                .is_some_and(|jet| jet.jet_reached_runway_head())
            {
                self.begin_pause_after_taxi_to_runway(id, effects.pristine_bones);
            }
            self.sync_jet_afterburner_sound(id);
            self.sync_jet_lockon_drawable_with_effects(id, effects, lockon_tick, false)?;

            self.maybe_play_jet_wheel_screech(id);
            #[cfg(feature = "game_client")]
            self.sync_jet_engine_ambient(id, effects)?;

            match action {
                JetAiTickAction::ReturnToBase => {
                    if let Some(jet) = self.objects.get_mut(&id) {
                        jet.aircraft.flights.return_to_base_requested = true;
                    }
                    if self.try_return_to_base_rearm_with_effects(id, effects) {
                        if let Some(jet) = self.objects.get_mut(&id) {
                            jet.leave_circling_dead_airfield();
                        }
                    }
                }
                JetAiTickAction::ResumePending => {
                    let Some(resume) = self.objects.get(&id).map(|jet| jet.aircraft.jet_ai.pending_resume) else {
                        continue;
                    };
                    if let HostJetPendingResume::AttackObject { target, forced, .. } = resume
                        && self.objects.get(&id).is_some_and(|jet| jet.transit.contained_by.is_some())
                        && !matches!(
                            self.get_able_to_attack_specific_object(
                                id,
                                target,
                                if forced { AbleToAttackType::NewTargetForced } else { AbleToAttackType::NewTarget },
                                true,
                            ),
                            CanAttackResult::Possible | CanAttackResult::PossibleAfterMoving
                        )
                    {
                        // A dead, captured or hidden victim no longer warrants
                        // launching a plane still waiting at its stall.
                        self.release_airfield_runway_for_jet(id);
                        if let Some(jet) = self.objects.get_mut(&id) {
                            jet.aircraft.jet_ai.has_pending_command = false;
                            jet.aircraft.jet_ai.pending_resume = HostJetPendingResume::None;
                        }
                        continue;
                    }
                    if resume == HostJetPendingResume::AiIdle {
                        if let Some(jet) = self.objects.get_mut(&id) {
                            jet.aircraft.jet_ai.has_pending_command = false;
                            jet.aircraft.jet_ai.pending_resume =
                                crate::game_logic::object::HostJetPendingResume::None;
                            jet.aircraft.jet_ai.return_to_base_frame = 0;
                        }
                        self.unit_command_ai_idle_owned_with_effects(id, effects)?;
                        continue;
                    }
                    // JetAIUpdate::aiDoCommand (2391–2459) keeps a flight order
                    // pending while the runway is busy and through taxi and takeoff.
                    // Applying Guard here would let its return path replace the
                    // runway route while the jet still uses SET_TAXIING.
                    if self.objects.get(&id).is_some_and(|jet| {
                        jet.transit.contained_by.is_some() && jet.is_runway_jet()
                    }) {
                        let _ = self.try_runway_takeoff_from_airfield_with_effects(id, effects);
                        continue;
                    }
                    let pending_enter = self.objects.get(&id).and_then(|jet| {
                        (jet.aircraft.jet_ai.pending_resume
                            == crate::game_logic::object::HostJetPendingResume::EnterOrRepair)
                            .then_some(jet.aircraft.jet_ai.pending_enter_airfield)
                            .flatten()
                    });
                    if let Some(jet) = self.objects.get_mut(&id) {
                        jet.apply_pending_jet_resume(
                            self.timing.frame,
                            &mut crate::game_logic::ObjectAudio::queue(&mut self.queued_audio_events),
                        );
                        if pending_enter.is_some() {
                            jet.aircraft.jet_ai.pending_enter_airfield = None;
                        }
                    }
                    match resume {
                        HostJetPendingResume::AttackObject { target, forced, max_shots } => {
                            // Revalidate the victim, weapon and relationship after
                            // taxi instead of firing or chasing from the hangar.
                            let accepted = if forced {
                                self.unit_command_force_attack_with_effects(id, target, effects)?
                            } else {
                                self.unit_command_attack_with_shots_and_effects(id, target, max_shots, effects)?
                            };
                            if !accepted {
                                self.unit_command_ai_idle_owned_with_effects(id, effects)?;
                            }
                            continue;
                        }
                        HostJetPendingResume::MoveTo(destination) => {
                            self.unit_command_move_to(id, destination);
                            continue;
                        }
                        _ => {}
                    }
                    if let Some(airfield_id) = pending_enter {
                        // C++ JetAIUpdate: after takeoff the pending
                        // AICMD_ENTER/AICMD_GET_REPAIRED is reissued through
                        // the normal command dispatch; the now-airborne jet
                        // reserves its space and enters RETURNING_FOR_LANDING.
                        let airborne = self.objects.get(&id).is_some_and(|jet| {
                            jet.status.airborne_target && jet.transit.contained_by.is_none()
                        });
                        if airborne {
                            let _ = self.try_jet_enter_or_repair_airfield_with_effects(
                                id, airfield_id, effects,
                            );
                            continue;
                        }
                        // Still on the ground: restore the pending command so
                        // the next post-takeoff resume reissues it.
                        if let Some(jet) = self.objects.get_mut(&id) {
                            jet.aircraft.jet_ai.has_pending_command = true;
                            jet.aircraft.jet_ai.pending_resume =
                                crate::game_logic::object::HostJetPendingResume::EnterOrRepair;
                            jet.aircraft.jet_ai.pending_enter_airfield = Some(airfield_id);
                        }
                    }
                    if self
                        .objects
                        .get(&id)
                        .is_some_and(|j| j.is_parked_at_airfield() || j.transit.contained_by.is_some())
                    {
                        let _ = self.try_runway_takeoff_from_airfield_with_effects(id, effects);
                    }
                }
                JetAiTickAction::None => {}
            }
            self.maybe_dock_produced_taxi_jet(id, effects);
        }
        for id in transfers {
            self.transfer_runway_reservation_to_next_in_line(id);
        }

        Ok(())
    }

    /// C++ `TurretAI::removeSelfAsTargeter` / `setCurrentVictim(NULL)`.
    fn prune_jet_targeters(&mut self, jet_id: ObjectId) {
        let now = self.timing.frame;
        let targeted = self
            .objects
            .get(&jet_id)
            .map(|jet| jet.aircraft.jet_ai.targeted_by.clone())
            .unwrap_or_default();
        if targeted.is_empty() {
            return;
        }
        for tid in targeted {
            let keep = self
                .objects
                .get(&tid)
                .is_some_and(|atk| atk.is_alive() && atk.targeting.target == Some(jet_id));
            if !keep {
                if let Some(jet) = self.objects.get_mut(&jet_id) {
                    jet.add_jet_targeter(tid, false, now);
                }
            }
        }
    }

    /// C++ `friend_enableAfterburners` start/stop via TheAudio.
    fn sync_jet_afterburner_sound(&mut self, jet_id: ObjectId) {
        let (on, playing, pos, template_name) = {
            let Some(jet) = self.objects.get(&jet_id) else {
                return;
            };
            (
                jet.aircraft.jet_ai.afterburners_on,
                jet.aircraft.jet_ai.afterburner_sound_playing,
                jet.get_position(),
                jet.identity.template_name.clone(),
            )
        };
        if on == playing {
            return;
        }
        if let Some(jet) = self.objects.get_mut(&jet_id) {
            jet.aircraft.jet_ai.afterburner_sound_playing = on;
        }
        self.queue_afterburner_per_unit_sound(jet_id, &template_name, pos, on);
    }

    /// C++ `getPerUnitSound("Afterburner")` then `TheAudio->addAudioEvent` /
    /// `removeAudioEvent`. Missing UnitSpecificSounds is NoSound — never the
    /// slot token.
    pub(crate) fn queue_afterburner_per_unit_sound(
        &mut self,
        object_id: ObjectId,
        _template_name: &str,
        pos: glam::Vec3,
        on: bool,
    ) {
        // CPP JetAIUpdate1696 captures the actual Object's immutable template,
        // not whichever same-name template is globally published later.
        let Some(object) = self.objects.get(&object_id) else {
            return;
        };
        let receiving = object.get_template().draw.receiving_client_template.is_some();
        let event = crate::game_logic::audio_dispatch_impl::resolve_receiving_per_unit_sound(
            object.get_template(),
            crate::game_logic::object::JET_AFTERBURNER_SOUND,
        )
        .and_then(|name| {
            crate::game_logic::host_move_ambient_audio::nonempty_audio_event_name(&name)
        });
        // Missing receiving slots are authoritative silence on start AND stop.
        // Keep the old token only for the unmigrated programmatic adapter.
        let Some(event) = event.or_else(|| {
            (!on && !receiving)
                .then(|| crate::game_logic::object::JET_AFTERBURNER_SOUND_STOP.to_string())
        }) else {
            return;
        };
        let request = crate::game_logic::AudioEventRequest::new(&event)
            .with_object(object_id)
            .with_position(pos);
        self.queue_audio_event(if on {
            request.looping()
        } else {
            request.stopping()
        });
    }

    /// C++ `JetTakeoffOrLandingState::update` first-contact MiscAudio
    /// `m_aircraftWheelScreech` (JetAIUpdate.cpp:818-836).
    pub(super) fn maybe_play_jet_wheel_screech(&mut self, jet_id: ObjectId) {
        self.play_jet_wheel_screech(jet_id, false);
    }

    pub(super) fn play_jet_wheel_screech(&mut self, jet_id: ObjectId, force_touchdown: bool) {
        use crate::game_logic::object::{
            JET_RTB_PHASE_LANDING, JET_WHEEL_SCREECH_SOUND, JET_WHEEL_SCREECH_Z_SLOP,
        };
        let pos = {
            let Some(jet) = self.objects.get(&jet_id) else {
                return;
            };
            if jet.aircraft.jet_ai.landing_sound_played {
                return;
            }
            if Self::object_is_produced_at_helipad(jet) {
                return;
            }
            if !force_touchdown && jet.aircraft.jet_ai.rtb_landing_phase != JET_RTB_PHASE_LANDING {
                return;
            }
            let pos = jet.get_position();
            if !force_touchdown {
                let ground = jet.motion.surface.ground_height + self.carrier_deck_height_for(jet);
                // C++ `zPos - zSlop <= groundZ`
                if pos.y - JET_WHEEL_SCREECH_Z_SLOP > ground {
                    return;
                }
            }
            pos
        };
        if let Some(jet) = self.objects.get_mut(&jet_id) {
            jet.aircraft.jet_ai.landing_sound_played = true;
        }
        let event = self.misc_audio_event(JET_WHEEL_SCREECH_SOUND);
        self.queue_audio_event(
            crate::game_logic::AudioEventRequest::new(&event)
                .with_object(jet_id)
                .with_position(pos),
        );
    }

    /// C++ PauseBeforeTakeoff after TAXI_TO_TAKEOFF reaches runwayStart.
    pub(super) fn begin_pause_after_taxi_to_runway(
        &mut self,
        jet_id: ObjectId,
        assets: Option<&dyn crate::assets::pristine_bones::PristineBoneAssets>,
    ) {
        let producer = self.objects.get(&jet_id).and_then(|j| j.work.producer_id);
        let approach_y = producer.and_then(|pid| {
            self.calc_airfield_pp_info(pid, jet_id, assets)
                .map(|info| info.runway_approach.y)
        });
        let mut end = {
            let Some(jet) = self.objects.get_mut(&jet_id) else {
                return;
            };
            if !jet.aircraft.jet_ai.taxi_to_takeoff {
                return;
            }
            let waited = jet.aircraft.jet_ai.takeoff_waited_for_taxi;
            let end = jet
                .aircraft.jet_ai
                .takeoff_runway_end
                .map(|p| glam::Vec3::new(p[0], p[1], p[2]));
            let dist = jet.aircraft.jet_ai.takeoff_runway_dist.max(1.0);
            let Some(end) = end else {
                jet.aircraft.jet_ai.taxi_to_takeoff = false;
                return;
            };
            jet.aircraft.jet_ai.taxi_to_takeoff = false;
            jet.begin_jet_runway_takeoff_in(
                self.timing.frame,
                end,
                dist,
                waited,
                self.rules.combat_rules.locomotor_definitions.receiving(),
            );
            end
        };
        // JetAIUpdate.cpp:774 raises only the path goal. The lift ramp
        // reads the physical runway end from a fresh PPInfo at :849.
        if let Some(y) = approach_y {
            end.y = y;
        }
        self.install_runway_route(jet_id, vec![end]);
    }

    pub(in crate::game_logic) fn receiving_jet_producer_location_owned(&mut self, id: ObjectId) {
        let Some(jet) = self.objects.get(&id) else {
            return;
        };
        if jet.jet_producer_location_vec().is_some()
            || !jet
                .thing()
                .template
                .draw.receiving_client_template
                .as_ref()
                .and_then(|template| template.receiving_ai_module_name())
                .is_some_and(|name| name.eq_ignore_ascii_case("JetAIUpdate"))
        {
            return;
        }
        let producer = jet.work.producer_id;
        let position = producer
            .and_then(|pid| self.objects.get(&pid))
            .map(|o| o.get_position());
        let reserved = producer.is_some_and(|pid| {
            self.objects
                .get(&pid)
                .is_some_and(|o| o.thing().template.docking.parking_place.is_some())
                && self.airfield_has_reserved_space(pid, id)
        });
        if let Some(jet) = self.objects.get_mut(&id) {
            jet.capture_jet_producer_location(position);
            if reserved {
                jet.apply_taxiing_locomotor_set_for_surfaces_in(
                    0,
                    self.rules.combat_rules.locomotor_definitions.receiving(),
                );
            } else {
                jet.apply_airborne_locomotor_set_in(self.rules.combat_rules.locomotor_definitions.receiving());
            }
        }
    }

    /// C++ `JetAIUpdate::getProducerLocation` — snapshot while the airfield lives.
    pub(super) fn snapshot_jet_producer_location(&mut self, jet_id: ObjectId) {
        let producer_id = {
            let Some(jet) = self.objects.get(&jet_id) else {
                return;
            };
            if jet.jet_producer_location_vec().is_some() {
                return;
            }
            jet.work.producer_id
        };
        let airfield_pos = producer_id.and_then(|pid| {
            self.objects
                .get(&pid)
                .filter(|airfield| airfield.is_alive())
                .map(|airfield| airfield.get_position())
        });
        if airfield_pos.is_none() && producer_id.is_some() {
            // Producer id still set but the object is gone — do not overwrite
            // with the jet's combat position; wait for a live snapshot or
            // the C++ own-pos fallback after producer is cleared.
            return;
        }
        if let Some(jet) = self.objects.get_mut(&jet_id) {
            jet.capture_jet_producer_location(airfield_pos);
        }
    }

    /// C++ RETURN_TO_DEAD_AIRFIELD then CIRCLING_DEAD_AIRFIELD.
    /// Damage only after arriving at the remembered wreck and entering circle.
    #[cfg(test)]
    pub(super) fn tick_return_or_circle_dead_airfield(&mut self, jet_id: ObjectId) -> generals_sim::GameLogicResult<()> {
        self.tick_return_or_circle_dead_airfield_with_effects(
            jet_id,
            &mut crate::game_logic::ScriptPresentationEffects::default(),
        )
    }

    fn tick_return_or_circle_dead_airfield_with_effects(
        &mut self,
        jet_id: ObjectId,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        {
            let Some(jet) = self.objects.get_mut(&jet_id) else {
                return Ok(());
            };
            if jet.jet_producer_location_vec().is_none() {
                jet.capture_jet_producer_location(None);
            }
        }
        let (needs, at_wreck, goal) = {
            let Some(jet) = self.objects.get(&jet_id) else {
                return Ok(());
            };
            (
                matches!(
                    jet.retained_ai_root_state(),
                    AIState::JetReturnToDeadAirfield | AIState::JetCirclingDeadAirfield
                ),
                jet.jet_circling_dead_airfield()
                    || (!jet.motion.navigation.waiting_for_path
                        && jet.movement.path.is_empty()
                        && jet.movement.target_position.is_none()),
                jet.jet_producer_location_vec(),
            )
        };
        if !needs {
            return Ok(());
        }
        if !at_wreck {
            if let Some(jet) = self.objects.get_mut(&jet_id) {
                jet.leave_circling_dead_airfield();
                if jet.targeting.target.is_some() || jet.targeting.target_location.is_some() {
                    jet.targeting.target = None;
                    jet.targeting.target_location = None;

                    jet.set_status_attacking(false);
                }
                if jet.retained_ai_root_state() != AIState::JetReturnToDeadAirfield {
                    jet.enter_jet_return_control(
                        true,
                        goal,
                        self.timing.frame,
                        &mut crate::game_logic::ObjectAudio::queue(&mut self.queued_audio_events),
                    );
                }
            }
            let need_path = self
                .objects
                .get(&jet_id)
                .is_some_and(|jet| jet.movement.path.is_empty() && !jet.motion.navigation.waiting_for_path);
            if need_path {
                if let Some(goal) = goal {
                    let _ = self.assign_unit_path(jet_id, goal, &[]);
                }
            }
            return Ok(());
        }
        let entered = self.objects.get_mut(&jet_id).is_some_and(|jet| {
            jet.enter_circling_dead_airfield(
                self.timing.frame,
                &mut crate::game_logic::ObjectAudio::queue(&mut self.queued_audio_events),
            )
        });
        if !entered
            && self
                .objects
                .get(&jet_id)
                .is_some_and(|jet| !jet.jet_circling_dead_airfield())
        {
            if let Some(jet) = self.objects.get_mut(&jet_id) {
                jet.aircraft.flights.return_to_base_requested = false;
            }
            // Full-ammo map placed units fail Circling::onEnter -> AI_IDLE.
            // No checked callback occurs between clear and this base entry.
            self.enter_base_ai_idle_after_dead_return_owned(jet_id);
            return Ok(());
        }
        if entered {
            // C++ JetOrHeliCirclingDeadAirfieldState::onEnter (JetAIUpdate.cpp:338-341):
            // play getPerUnitSound("VoiceLowFuel") at the jet object id. Missing
            // UnitSpecificSounds is silent (NoSound) — never the slot token or
            // an invented `{template}VoiceLowFuel` concat.
            if let Some(jet) = self.objects.get(&jet_id) {
                let pos = jet.get_position();
                if let Some(event) =
                    crate::game_logic::audio_dispatch_impl::resolve_receiving_per_unit_sound(
                        jet.get_template(),
                        "VoiceLowFuel",
                    )
                {
                    self.queue_audio_event(
                        crate::game_logic::AudioEventRequest::new(&event)
                            .with_object(jet_id)
                            .with_position(pos)
                            .with_priority(90),
                    );
                }
            }
        }
        let damage = self.objects.get(&jet_id).map_or(0.0, Object::circling_fuel_damage);
        if damage > 0.0 {
            self.apply_settled_damage_owned_with_effects(
                jet_id,
                damage,
                None,
                crate::game_logic::combat::DamageType::Unresistable,
                crate::game_logic::host_usa_pilot::HostDeathType::Normal,
                None,
                presentation_effects,
            )?;
        }
        // C++ advances the search counter after damage. A successful search
        // assigns the new producer and completes the circling state into Idle.
        let search_due = self.objects.get_mut(&jet_id).is_some_and(|jet| {
            jet.is_alive()
                && jet.jet_circling_dead_airfield()
                && jet.aircraft.jet_ai.circling_airfield_search.tick()
        });
        if search_due && self.reserve_nearest_friendly_airfield(jet_id).is_some() {
            self.enter_base_ai_idle_after_dead_return_owned(jet_id);
        }
        Ok(())
    }
}
