//! Airfield landing commands, return-to-base legs, and stall docking.

use super::*;

impl GameLogic {
    /// C++ `JetAIUpdate::doLandingCommand` — reserve, re-home producer, RTB.
    pub(crate) fn do_jet_landing_command(
        &mut self,
        jet_id: ObjectId,
        airfield_id: ObjectId,
    ) -> bool {
        self.do_jet_landing_command_with_effects(jet_id, airfield_id, &mut Default::default())
    }
    pub(crate) fn do_jet_landing_command_with_effects(
        &mut self,
        jet_id: ObjectId,
        airfield_id: ObjectId,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> bool {
        let Some(jet) = self.objects.get(&jet_id) else {
            return false;
        };
        if !jet.is_alive() || !Self::is_aircraft(jet) {
            return false;
        }
        if jet.jet_ai.landing_in_progress {
            return true;
        }
        if Self::object_is_produced_at_helipad(jet) {
            return false;
        }
        let airfield_ok = self.objects.get(&airfield_id).is_some_and(|af| {
            af.is_alive()
                && Self::has_usable_airfield_parking_behavior(af)
                && af.is_kind_of(KindOf::FSAirfield)
        });
        if !airfield_ok {
            return false;
        }
        if jet.contained_by == Some(airfield_id) && jet.ai_state() == AIState::Docked {
            return true;
        }
        // C++ JetAIUpdate::aiDoCommand (JetAIUpdate.cpp:2413-2443): a grounded
        // jet (!ALLOW_AIR_LOCO) ordered to Enter/GetRepaired ignores the
        // command when already parked at that airfield; otherwise the command
        // is stored as pending and the jet enters TAKING_OFF_AWAIT_CLEARANCE.
        // When takeoff completes, the pending command is reissued — only then
        // does doLandingCommand run, with the jet airborne.
        // C++ reads the ALLOW_AIR_LOCO flag; the host residual accessor folds
        // in containment and map-placed airborne jets that never taxied (they
        // use the air locomotor without the flag ever being set).
        // C++ invariant (JetAIUpdate::getProducerLocation): a jet with no
        // reserved parking space is always given the air locomotor, so
        // !ALLOW_AIR_LOCO implies the jet is parked at or taxiing out of an
        // airfield it reserves space from. An uncontained, reservationless
        // grounded jet is production-unreachable in C++; the takeoff
        // redirection would deadlock it (no runway to take off from), so it
        // falls through to the direct landing instead.
        let grounded = !jet.jet_allows_air_loco()
            && (jet.contained_by.is_some()
                || self
                    .airfield_parking_spaces
                    .airfields_for_aircraft(jet_id)
                    .next()
                    .is_some());
        if grounded {
            let parked_at_target = jet.producer_id == Some(airfield_id)
                && (jet.is_parked_at_airfield() || jet.contained_by.is_some());
            if parked_at_target {
                return true;
            }
            if let Some(jet) = self.objects.get_mut(&jet_id) {
                jet.jet_ai.has_pending_command = true;
                jet.jet_ai.pending_resume =
                    crate::game_logic::object::HostJetPendingResume::EnterOrRepair;
                jet.jet_ai.pending_enter_airfield = Some(airfield_id);
                jet.jet_ai.landing_in_progress = false;
            }
            return self.try_runway_takeoff_from_airfield_with_effects(jet_id, effects);
        }
        let old_producer = jet.producer_id;
        if old_producer.is_some() && old_producer != Some(airfield_id) {
            let _ = self.release_airfield_parking_space_for_jet(jet_id);
        }
        if self
            .reserve_airfield_parking_space(airfield_id, jet_id)
            .is_none()
        {
            return false;
        }
        if let Some(jet) = self.objects.get_mut(&jet_id) {
            jet.producer_id = Some(airfield_id);
            jet.return_to_base_requested = true;
            jet.jet_ai.landing_in_progress = true;
            jet.jet_ai.allow_interrupt_for_reload = false;
            jet.target = None;
            jet.set_status_attacking(false);
        }
        self.try_return_to_base_rearm_with_effects(jet_id, effects)
    }

    pub(crate) fn try_jet_enter_or_repair_airfield(
        &mut self,
        jet_id: ObjectId,
        airfield_id: ObjectId,
    ) -> bool {
        self.try_jet_enter_or_repair_airfield_with_effects(
            jet_id,
            airfield_id,
            &mut Default::default(),
        )
    }
    pub(crate) fn try_jet_enter_or_repair_airfield_with_effects(
        &mut self,
        jet_id: ObjectId,
        airfield_id: ObjectId,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> bool {
        self.do_jet_landing_command_with_effects(jet_id, airfield_id, effects)
    }

    /// C++ `JetOrHeliReturnForLandingState::onEnter` uses the producer's
    /// parking module while it is usable. A missing producer starts a
    /// search for an allied airfield that can reserve an authored stall.
    fn select_and_reserve_airfield_for_return(&mut self, jet_id: ObjectId) -> Option<ObjectId> {
        let producer_id = self.objects.get(&jet_id)?.producer_id;

        if let Some(producer_id) = producer_id {
            // getPP(producer) is authoritative regardless of controller, and
            // reserve failure must not search a second producer or clear it.
            if self
                .objects
                .get(&producer_id)
                .is_some_and(Self::has_usable_airfield_parking_behavior)
            {
                return self
                    .reserve_airfield_parking_space(producer_id, jet_id)
                    .map(|_| producer_id);
            }
            let _ = self.release_airfield_parking_space_for_jet(jet_id);
            if let Some(jet) = self.objects.get_mut(&jet_id) {
                jet.producer_id = None;
            }
        }

        self.reserve_nearest_friendly_airfield(jet_id)
    }

    /// C++ findSuitableAirfield filters candidates before parking admission.
    pub(super) fn reserve_nearest_friendly_airfield(&mut self, jet_id: ObjectId) -> Option<ObjectId> {
        let jet = self.objects.get(&jet_id)?;
        let jet_position = jet.get_position();
        let off_map = jet.status.off_map;
        let mut candidates: Vec<(ObjectId, f32)> = self
            .objects
            .registered()
            .filter_map(|(&airfield_id, airfield)| {
                (airfield_id != jet_id
                    && airfield.status.off_map == off_map
                    && Self::has_usable_airfield_parking_behavior(airfield)
                    && airfield.is_alive()
                    && !airfield.status.under_construction
                    && self.is_friendly_airfield(jet_id, airfield_id))
                .then(|| {
                    (airfield_id, {
                        let d = airfield.get_position() - jet_position;
                        d.x * d.x + d.z * d.z
                    })
                })
            })
            .collect();
        candidates.sort_by(|(left_id, left_distance), (right_id, right_distance)| {
            left_distance
                .total_cmp(right_distance)
                .then_with(|| left_id.0.cmp(&right_id.0))
        });
        candidates.into_iter().find_map(|(airfield_id, _)| {
            self.reserve_airfield_parking_space(airfield_id, jet_id)
                .map(|_| airfield_id)
        })
    }

    /// Ownerless legacy airfield bound to a jet's live landing/RTB leg.
    /// C++ keeps the producer airfield by liveness alone
    /// (JetOrHeliReturnForLandingState::onEnter getPP(producerID),
    /// JetAIUpdate.cpp:1509-1511) and `doLandingCommand`
    /// (JetAIUpdate.cpp:2277-2312) accepts the commanded airfield without an
    /// ownership/relationship check; a C++ team-owned airfield always has a
    /// controlling player, so the host's ownerless legacy objects never hit
    /// the one-sided-owner veto while their jet flies an explicit leg.
    fn jet_rtb_leg_bound_to_ownerless_airfield(
        &self,
        jet_id: ObjectId,
        airfield_id: ObjectId,
    ) -> bool {
        let Some(airfield) = self.objects.get(&airfield_id) else {
            return false;
        };
        if airfield.owner_player_id.is_some()
            || !Self::has_usable_airfield_parking_behavior(airfield)
        {
            return false;
        }
        self.objects.get(&jet_id).is_some_and(|jet| {
            jet.is_alive()
                && jet.producer_id == Some(airfield_id)
                && (jet.jet_ai.landing_in_progress
                    || jet.return_to_base_requested
                    || jet.contained_by == Some(airfield_id))
        })
    }

    /// Physical ReturnToBase command authority.  The command executor passes
    /// a frozen player id, then this method revalidates that exact ownership
    /// before it writes a request or reserves an airfield slot.
    pub(crate) fn request_return_to_base(&mut self, jet_id: ObjectId, player_id: u32) -> bool {
        self.request_return_to_base_with_effects(jet_id, player_id, &mut Default::default())
    }
    pub(crate) fn request_return_to_base_with_effects(
        &mut self,
        jet_id: ObjectId,
        player_id: u32,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> bool {
        let can_request = self.objects.get(&jet_id).is_some_and(|jet| {
            jet.is_alive()
                && Self::is_aircraft(jet)
                && jet.owner_player_id == Some(player_id)
                && self.player_owner_for_host_object(jet) == Some(player_id)
        });
        if !can_request {
            return false;
        }
        if let Some(jet) = self.objects.get_mut(&jet_id) {
            jet.return_to_base_requested = true;
        }
        if self.try_return_to_base_rearm_with_effects(jet_id, effects) {
            true
        } else {
            // A physical command that cannot reserve a C++-valid parking
            // place is not accepted optimistically.
            if let Some(jet) = self.objects.get_mut(&jet_id) {
                jet.return_to_base_requested = false;
            }
            false
        }
    }

    /// C++ JetAIUpdate return/land/rearm residual.  Every tick revalidates
    /// the selected producer or allied airfield before it can keep a parking
    /// reservation, so capture/destruction cannot route a jet into an enemy
    /// or same-faction other-player hangar.
    pub(crate) fn try_return_to_base_rearm(&mut self, jet_id: ObjectId) -> bool {
        self.try_return_to_base_rearm_with_effects(jet_id, &mut Default::default())
    }
    pub(crate) fn try_return_to_base_rearm_with_effects(
        &mut self,
        jet_id: ObjectId,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> bool {
        let (needs_rearm, requested, jet_position) = {
            let Some(jet) = self.objects.get(&jet_id) else {
                return false;
            };
            if !jet.is_alive() || !Self::is_aircraft(jet) {
                return false;
            }
            (
                jet.is_out_of_special_reload_ammo(self.frame),
                jet.return_to_base_requested,
                jet.get_position(),
            )
        };
        // A docked jet mid-clip-reload no longer reads needs_rearm (clip is
        // partially full), but C++ RELOAD_AMMO keeps running to its
        // m_reloadDoneFrame (JetAIUpdate.cpp:1464-1470) — the parked rearm
        // tick must still progress and complete through this entry point.
        let docked_rearm_pending = self.objects.get(&jet_id).is_some_and(|jet| {
            jet.contained_by.is_some() && jet.airfield_rearm_ready_frame().is_some()
        });
        // A jet flying an in-progress RTB landing leg (APPROACH/LANDING/TAXI)
        // keeps progressing through the leg regardless of its current ammo
        // state: C++ JetAIUpdate drives RETURNING_FOR_LANDING → LANDING →
        // DOING_LANDING/TAXI as sequential states once entered
        // (JetAIUpdate.cpp:1509-1541, 2277-2312); isOutOfSpecialReloadAmmo
        // only gates entering the return, not continuing an open leg.
        let rtb_leg_in_progress = self
            .objects
            .get(&jet_id)
            .is_some_and(|jet| jet.jet_ai.landing_in_progress || jet.jet_ai.rtb_landing_phase != 0);
        if !needs_rearm && !requested && !docked_rearm_pending && !rtb_leg_in_progress {
            return false;
        }

        let Some(airfield_id) = self.select_and_reserve_airfield_for_return(jet_id) else {
            return false;
        };
        let Some((metadata, airfield_position)) =
            self.objects.get(&airfield_id).and_then(|airfield| {
                Self::has_usable_airfield_parking_behavior(airfield)
                    .then(|| {
                        airfield
                            .thing()
                            .template
                            .parking_place
                            .clone()
                            .map(|metadata| (metadata, airfield.get_position()))
                    })
                    .flatten()
            })
        else {
            let _ = self.release_airfield_parking_space_for_jet(jet_id);
            return false;
        };
        if self
            .objects
            .get(&jet_id)
            .is_some_and(Self::object_is_produced_at_helipad)
        {
            return self.continue_helipad_landing(jet_id, airfield_id, &metadata);
        }
        if !self.airfield_has_reserved_space(airfield_id, jet_id) {
            let _ = self.release_airfield_parking_space_for_jet(jet_id);
            return false;
        }

        let already_docked = self
            .objects
            .get(&jet_id)
            .is_some_and(|jet| jet.contained_by == Some(airfield_id));
        let runway_index = if already_docked || !metadata.has_runways {
            None
        } else {
            match self.reserve_airfield_runway_ex(airfield_id, jet_id, true) {
                Some(index) => Some(index),
                None => {
                    // C++ LANDING_AWAIT_CLEARANCE — keep the stall, wait for the strip.
                    return self.airfield_has_reserved_space(airfield_id, jet_id);
                }
            }
        };

        let ppinfo = self.calc_airfield_pp_info(airfield_id, jet_id, effects.pristine_bones);
        let pad = if let Some(info) = ppinfo {
            info.parking_space
        } else {
            use crate::game_logic::host_dock_contain_exit_heal_residual::PARKING_PLACE_RUNWAY_PREP_SPACING;
            let mut pad = airfield_position;
            if let Some(index) = runway_index {
                let runway_count = metadata.runway_count().unwrap_or(1);
                pad.x += (index as f32 - (runway_count.saturating_sub(1) as f32 * 0.5))
                    * PARKING_PLACE_RUNWAY_PREP_SPACING;
            }
            pad.y += metadata.landing_deck_height_offset;
            pad
        };
        if let Some(jet) = self.objects.get_mut(&jet_id) {
            if matches!(
                jet.retained_ai_root_state(),
                AIState::JetReturnToDeadAirfield | AIState::JetCirclingDeadAirfield
            ) {
                jet.enter_jet_return_control(
                    false,
                    None,
                    self.frame,
                    &mut crate::game_logic::ObjectAudio::queue(&mut self.queued_audio_events),
                );
            }
        }
        let prep = ppinfo.map(|info| info.runway_prep).unwrap_or(pad);
        let approach = ppinfo.map(|info| info.runway_approach).unwrap_or(pad);
        let runway_end = ppinfo.map(|info| info.runway_end).unwrap_or(approach);
        let runway_start = ppinfo.map(|info| info.runway_start).unwrap_or(pad);
        let intermediate = ppinfo.and_then(|info| taxi_intermediate_point(&info));
        let (phase, airborne) = self
            .objects
            .get(&jet_id)
            .map(|jet| (jet.jet_ai.rtb_landing_phase, jet.status.airborne_target))
            .unwrap_or((0, true));
        const WAYPOINT: f32 = 12.0;
        const WAYPOINT_SQ: f32 = WAYPOINT * WAYPOINT;
        const APPROACH_RANGE_SQ: f32 = 120.0 * 120.0;

        if already_docked
            || (horiz_dist_sq(jet_position, pad) <= WAYPOINT_SQ
                && (phase >= crate::game_logic::object::JET_RTB_PHASE_TAXI || !airborne))
        {
            return self.dock_jet_at_airfield_pad_with_effects(jet_id, airfield_id, pad, effects);
        }

        // C++ JetAIUpdate re-evaluates its state machine every update. When a
        // previously assigned RTB approach/taxi path has already been consumed
        // (empty path, idle, no target) the next call must progress to the
        // dock instead of re-issuing an identical approach leg forever.
        // C++ JetOrHeliTaxiState::onEnter destroys the obsolete move and
        // rebuilds the taxi leg, and arrival hands off to
        // JetOrHeliParkOrientState whose update() snaps the jet onto
        // parkingSpace (JetAIUpdate.cpp:1188-1195 setPosition(hoverloc)). A
        // taxi-phase jet inside the parking apron (within one taxi spacing of
        // its reserved pad) whose current move is NOT a fresh taxi leg toward
        // the pad — idle, or still carrying a stale approach leg — is parked
        // and docks immediately.
        let rtb_path_complete = self.objects.get(&jet_id).is_some_and(|jet| {
            jet.movement.path.is_empty()
                && !jet.status.moving
                && jet.movement.target_position.is_none()
                && jet.ai_state() == AIState::Moving
        });
        use crate::game_logic::host_dock_contain_exit_heal_residual::PARKING_PLACE_RUNWAY_PREP_SPACING;
        let apron_reach_sq = {
            let pad_reach =
                horiz_dist_sq(airfield_position, pad).sqrt() + PARKING_PLACE_RUNWAY_PREP_SPACING;
            pad_reach * pad_reach
        };
        let apron_arrived = self.objects.get(&jet_id).is_some_and(|jet| {
            jet.jet_ai.rtb_landing_phase >= crate::game_logic::object::JET_RTB_PHASE_TAXI
                && jet.movement.target_position != Some(pad)
                && horiz_dist_sq(jet.get_position(), pad) <= apron_reach_sq
        });
        if rtb_path_complete || apron_arrived {
            return self.dock_jet_at_airfield_pad_with_effects(jet_id, airfield_id, pad, effects);
        }
        if phase >= crate::game_logic::object::JET_RTB_PHASE_TAXI
            || (phase >= crate::game_logic::object::JET_RTB_PHASE_LANDING
                && horiz_dist_sq(jet_position, runway_start) <= WAYPOINT_SQ)
        {
            if phase < crate::game_logic::object::JET_RTB_PHASE_TAXI {
                // Live-host wheels-down: taxi start is first ground contact
                // when the landing path never lowered Y to the deck.
                self.play_jet_wheel_screech(jet_id, true);
            }
            let taxi_surfaces = self.locomotor_surfaces_at(jet_position);
            if let Some(jet) = self.objects.get_mut(&jet_id) {
                jet.jet_ai.rtb_landing_phase = crate::game_logic::object::JET_RTB_PHASE_TAXI;
                jet.jet_ai.landing_in_progress = false;
                jet.status.airborne_target = false;
                jet.apply_taxiing_locomotor_set_for_surfaces_in(
                    taxi_surfaces,
                    self.locomotor_definitions.receiving(),
                );
                // C++ JetOrHeliTaxiState::onEnter (JetAIUpdate.cpp:615-616).
                jet.set_precise_z_and_ultra_accurate(true);
                jet.target = None;
                jet.set_status_attacking(false);
            }
            self.release_airfield_runway_for_jet(jet_id);
            let was_taxi = phase >= crate::game_logic::object::JET_RTB_PHASE_TAXI;
            if was_taxi {
                let need_path = self
                    .objects
                    .get(&jet_id)
                    .is_some_and(|jet| jet.movement.path.is_empty() && !jet.waiting_for_path);
                if !need_path {
                    return true;
                }
            }
            let mut taxi = vec![prep];
            if let Some(inter) = intermediate {
                taxi.push(inter);
            }
            taxi.push(pad);
            return self.assign_rtb_path(jet_id, &taxi);
        }

        if horiz_dist_sq(jet_position, approach) > APPROACH_RANGE_SQ {
            let was_approach = phase == crate::game_logic::object::JET_RTB_PHASE_APPROACH;
            let mut entered_move = false;
            if let Some(jet) = self.objects.get_mut(&jet_id) {
                jet.jet_ai.rtb_landing_phase = crate::game_logic::object::JET_RTB_PHASE_APPROACH;
                jet.jet_ai.landing_in_progress = true;
                jet.apply_airborne_locomotor_set_in(self.locomotor_definitions.receiving());
                jet.target = None;
                jet.set_status_attacking(false);
                entered_move = jet.ai_state() != AIState::Moving;
                if entered_move {
                    jet.set_ai_state(
                        AIState::Moving,
                        self.frame,
                        &mut crate::game_logic::ObjectAudio::queue(&mut self.queued_audio_events),
                    );
                }
            }
            {}
            // C++ aircraft approach legs never fail closed on the ground
            // grid: RETURNING_FOR_LANDING's onEnter issues the move
            // (JetAIUpdate.cpp:1536-1541) and AIInternalMoveToState flies the
            // raw goal. Install the approach leg directly when the leftover
            // pathfinder refuses an off-grid air goal so an accepted landing
            // command is not rejected after its reservation was made.
            if was_approach {
                let need_path = self
                    .objects
                    .get(&jet_id)
                    .is_some_and(|jet| jet.movement.path.is_empty() && !jet.waiting_for_path);
                if !need_path {
                    return true;
                }
            }
            return self.assign_rtb_path(jet_id, &[approach]);
        }

        let was_landing = self.objects.get(&jet_id).is_some_and(|jet| {
            jet.jet_ai.rtb_landing_phase == crate::game_logic::object::JET_RTB_PHASE_LANDING
        });
        if let Some(jet) = self.objects.get_mut(&jet_id) {
            if jet.jet_ai.rtb_landing_phase != crate::game_logic::object::JET_RTB_PHASE_LANDING {
                jet.jet_ai.landing_sound_played = false;
            }
            jet.jet_ai.rtb_landing_phase = crate::game_logic::object::JET_RTB_PHASE_LANDING;
            jet.jet_ai.landing_in_progress = true;
            jet.apply_airborne_locomotor_set_in(self.locomotor_definitions.receiving());
            jet.set_precise_z_and_ultra_accurate(true);
            if jet.min_speed > 0.0 {
                jet.movement.max_speed = jet.min_speed;
            }
            jet.target = None;
            jet.set_status_attacking(false);
        }
        if was_landing {
            let need_path = self
                .objects
                .get(&jet_id)
                .is_some_and(|jet| jet.movement.path.is_empty() && !jet.waiting_for_path);
            if !need_path {
                self.maybe_play_jet_wheel_screech(jet_id);
                return true;
            }
        }
        let ok = self.assign_rtb_path(jet_id, &[approach, runway_end, runway_start]);
        self.maybe_play_jet_wheel_screech(jet_id);
        ok
    }

    fn assign_rtb_path(&mut self, jet_id: ObjectId, points: &[glam::Vec3]) -> bool {
        if points.is_empty() {
            return false;
        }
        let dest = *points.last().unwrap();
        let via: Vec<glam::Vec3> = points[..points.len() - 1].to_vec();
        if self.assign_unit_path(jet_id, dest, &via) {
            return true;
        }
        let route = self.route_for_points(points.to_vec());
        if let Some(jet) = self.objects.get_mut(&jet_id) {
            jet.target = None;
            jet.set_status_attacking(false);
            if jet.ai_state() != AIState::Moving {
                jet.set_ai_state(
                    AIState::Moving,
                    self.frame,
                    &mut crate::game_logic::ObjectAudio::queue(&mut self.queued_audio_events),
                );
            }
            jet.movement.path = route;
            jet.movement.path_cursor = jet.movement.path.cursor_start();
            jet.movement.target_position = Some(dest);
            jet.is_attack_path = false;
            jet.is_exact_path = false;
            jet.refresh_follow_path_extra_distance();
            jet.set_status_moving(true);
        }
        true
    }

    /// Production-exit taxi completion (C++ exitObjectViaDoor residual): a
    /// non-helipad jet produced at a ParkInHangars=No airfield taxies
    /// hangarInternal -> parkingSpace through aiFollowExitProductionPath and
    /// parks once it reaches its reserved stall. Takeoff/landing taxi legs
    /// are excluded by their own state markers; only the production-exit
    /// leg matches this predicate.
    pub(super) fn maybe_dock_produced_taxi_jet(
        &mut self,
        jet_id: ObjectId,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) {
        let Some(jet) = self.objects.get(&jet_id) else {
            return;
        };
        if !jet.is_alive() || !Self::is_aircraft(jet) {
            return;
        }
        if Self::object_is_produced_at_helipad(jet) {
            return;
        }
        if jet.status.airborne_target || jet.contained_by.is_some() {
            return;
        }
        if jet.jet_ai.taxi_to_takeoff
            || jet.jet_ai.takeoff_in_progress
            || jet.jet_ai.landing_in_progress
            || jet.jet_ai.rtb_landing_phase != 0
        {
            return;
        }
        let Some(af_id) = jet.producer_id else {
            return;
        };
        if !self.airfield_has_reserved_space(af_id, jet_id) {
            return;
        }
        if !self
            .objects
            .get(&af_id)
            .is_some_and(Self::has_usable_airfield_parking_behavior)
        {
            return;
        }
        let Some(info) = self.calc_airfield_pp_info(af_id, jet_id, effects.pristine_bones) else {
            return;
        };
        // ParkInHangars=Yes jets dock at placement and never reach here
        // uncontained; a hangar==parking pose has nothing to taxi to.
        if horiz_dist_sq(info.hangar_internal, info.parking_space) <= 1.0 {
            return;
        }
        let Some(pos) = self.objects.get(&jet_id).map(|jet| jet.get_position()) else {
            return;
        };
        const WAYPOINT_SQ: f32 = 12.0 * 12.0;
        if horiz_dist_sq(pos, info.parking_space) > WAYPOINT_SQ {
            return;
        }
        self.dock_jet_at_airfield_pad_with_effects(jet_id, af_id, info.parking_space, effects);
    }

    #[cfg_attr(not(test), allow(dead_code))]
    pub(super) fn dock_jet_at_airfield_pad(
        &mut self,
        jet_id: ObjectId,
        airfield_id: ObjectId,
        pad: glam::Vec3,
    ) -> bool {
        self.dock_jet_at_airfield_pad_with_effects(
            jet_id,
            airfield_id,
            pad,
            &mut Default::default(),
        )
    }
    pub(super) fn dock_jet_at_airfield_pad_with_effects(
        &mut self,
        jet_id: ObjectId,
        airfield_id: ObjectId,
        pad: glam::Vec3,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> bool {
        if !self.airfield_transfer_clear(jet_id, Some(airfield_id), pad) {
            return false;
        }
        let pose_frame = self.frame;
        let parking_orientation = self
            .calc_airfield_pp_info(airfield_id, jet_id, effects.pristine_bones)
            .map(|info| info.parking_orientation);
        let taxi_surfaces = self.locomotor_surfaces_at(pad);
        let Some(producer_birth) = self
            .objects
            .get(&airfield_id)
            .map(|airfield| std::sync::Arc::downgrade(&airfield.visual_draw_identity_token))
        else {
            return false;
        };
        {
            let Some(jet) = self.objects.get_mut(&jet_id) else {
                self.release_airfield_runway_for_jet(jet_id);
                return false;
            };
            jet.set_parking_reference_with_partition_owner(
                Some(airfield_id),
                &mut self.partition_manager,
            );
            jet.set_ai_state(
                AIState::Docked,
                self.frame,
                &mut crate::game_logic::ObjectAudio::queue(&mut self.queued_audio_events),
            );
            jet.set_status_moving(false);
            jet.status.airborne_target = false;
            jet.jet_ai.landing_in_progress = false;
            jet.jet_ai.rtb_landing_phase = 0;
            jet.apply_taxiing_locomotor_set_for_surfaces_in(
                taxi_surfaces,
                self.locomotor_definitions.receiving(),
            );
            // C++ JetOrHeliTaxiState / JetTakeoffOrLandingState::onExit.
            jet.set_precise_z_and_ultra_accurate(false);
            jet.set_allow_invalid_position(false);
            jet.target = None;
            jet.movement.clear_path();
            jet.movement.target_position = None;
        }
        if !self.set_owned_object_position_with_effects(jet_id, pad, pose_frame, effects)
            || !self.airfield_producer_is_current(airfield_id, &producer_birth)
        {
            return false;
        }
        if let Some(jet) = self.objects.get_mut(&jet_id) {
            // C++ JetOrHeliParkOrientState: setLocomotorGoalOrientation(parkingOrientation).
            // Live dock snaps pose; leftover already matches C++.
            if let Some(orient) = parking_orientation {
                jet.set_orientation_with_partition_owner(orient, &mut self.partition_manager);
            }
            jet.return_to_base_requested = false;
            {}
            jet.begin_parked_airfield_rearm(self.frame);
            let _ = jet.tick_parked_airfield_rearm(self.frame);
        }
        self.admit_object_drawable_deselection(jet_id);
        // C++ ParkingPlaceBehavior holds the stall (m_objectID) so the airfield
        // knows its parked aircraft; live pairs the docked contained_by marker
        // with the container listing (contained_units mirror). Direct list
        // push: the parking reservation is the capacity authority, not the
        // garrison max.
        if let Some(airfield) = self.objects.get_mut(&airfield_id) {
            if let Some(building) = airfield.building_data.as_mut() {
                if !building.garrisoned_units.contains(&jet_id) {
                    building.garrisoned_units.push(jet_id);
                }
            } else if !airfield.occupants.contains(&jet_id) {
                airfield.occupants.push(jet_id);
            }
        }
        self.release_airfield_runway_for_jet(jet_id);
        self.sync_airfield_hangar_doors(airfield_id);
        if let Some(jet) = self.objects.get_mut(&jet_id) {
            jet.begin_parked_airfield_rearm(self.frame);
            let _ = jet.tick_parked_airfield_rearm(self.frame);
        }
        true
    }
}
