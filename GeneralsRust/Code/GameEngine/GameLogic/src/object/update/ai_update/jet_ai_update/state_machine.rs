//! JetAIUpdate runway/helipad state machine transitions, taxiing, and takeoff/landing paths.

use super::*;

impl JetStateMachine {
    pub(super) fn new(needs_runway: bool) -> Self {
        Self {
            state: None,
            needs_runway,
            pause_until: 0,
            pause_transfer: 0,
            rearm: None,
            circling_airfield_search: AirfieldSearchCadence::default(),
            landing_sound_played: false,
            takeoff_max_lift: 0.0,
            takeoff_max_speed: 0.0,
            waited_for_taxi_id: INVALID_ID,
            reset_timer: false,
            pause_afterburners: false,
            taxi_path_issued: false,
            flight_path_issued: false,
            skip_current: false,
            heli_path: [Coord3D::new(0.0, 0.0, 0.0), Coord3D::new(0.0, 0.0, 0.0)],
            heli_index: 0,
            heli_parking_loc: Coord3D::new(0.0, 0.0, 0.0),
            heli_parking_orientation: 0.0,
        }
    }

    /// C++ JetPauseBeforeTakeoffState::findWaiter (JetAIUpdate.cpp:1253-1281)
    fn find_waiter(&mut self, jet_ai: &JetAIUpdate) -> bool {
        let mut found = false;
        let _ = jet_ai.with_producer_parking_place(|pp| {
            let count = pp.get_runway_count();
            for i in 0..count {
                let other = pp.get_runway_reservation(i, RunwayReservationType::Takeoff);
                if other == INVALID_ID || other == jet_ai.object_id {
                    continue;
                }
                if is_registered_taxi_to_takeoff(other) {
                    if self.waited_for_taxi_id == INVALID_ID {
                        self.waited_for_taxi_id = other;
                    }
                    found = true;
                    break;
                }
            }
        });
        found
    }

    pub(super) fn set_state(
        &mut self,
        state: JetAIStateType,
        ai: &mut UnitAiStateLoan<'_, '_>,
        driver: &mut AIStateMachineDriver<'_>,
        jet_ai: &mut JetAIUpdate,
    ) {
        if let Some(prev) = self.state {
            self.on_exit(prev, ai, driver, jet_ai);
        }
        self.state = Some(state);
        self.on_enter(ai, driver, jet_ai);
    }

    pub(super) fn clear(
        &mut self,
        ai: &mut UnitAiStateLoan<'_, '_>,
        driver: &mut AIStateMachineDriver<'_>,
        jet_ai: &mut JetAIUpdate,
    ) {
        if let Some(prev) = self.state {
            self.on_exit(prev, ai, driver, jet_ai);
        }
        self.state = None;
    }

    pub(super) fn update(
        &mut self,
        ai: &mut UnitAiStateLoan<'_, '_>,
        driver: &mut AIStateMachineDriver<'_>,
        jet_ai: &mut JetAIUpdate,
    ) {
        let Some(state) = self.state else {
            return;
        };
        let status = self.on_update(state, ai, driver, jet_ai);
        if status.is_success() {
            if let Some(next) = self.next_state_success(state) {
                self.set_state(next, ai, driver, jet_ai);
            } else {
                self.on_exit(state, ai, driver, jet_ai);
                self.state = None;
            }
        } else if status.is_failure() {
            if let Some(next) = self.next_state_failure(state) {
                self.set_state(next, ai, driver, jet_ai);
            } else {
                self.on_exit(state, ai, driver, jet_ai);
                self.state = None;
            }
        }
    }

    fn next_state_success(&self, state: JetAIStateType) -> Option<JetAIStateType> {
        if self.needs_runway {
            match state {
                JetAIStateType::ReturningForLanding => Some(JetAIStateType::LandingAwaitClearance),
                JetAIStateType::TakingOffAwaitClearance => Some(JetAIStateType::TaxiToTakeoff),
                JetAIStateType::TaxiToTakeoff => Some(JetAIStateType::PauseBeforeTakeoff),
                JetAIStateType::PauseBeforeTakeoff => Some(JetAIStateType::TakingOff),
                JetAIStateType::TakingOff => None,
                JetAIStateType::LandingAwaitClearance => Some(JetAIStateType::Landing),
                JetAIStateType::Landing => Some(JetAIStateType::TaxiFromLanding),
                JetAIStateType::TaxiFromLanding => Some(JetAIStateType::OrientForParkingPlace),
                JetAIStateType::TaxiFromHangar => Some(JetAIStateType::OrientForParkingPlace),
                JetAIStateType::OrientForParkingPlace => Some(JetAIStateType::ReloadAmmo),
                JetAIStateType::ReloadAmmo => None,
                JetAIStateType::ReturnToDeadAirfield => Some(JetAIStateType::CirclingDeadAirfield),
                JetAIStateType::CirclingDeadAirfield => None,
            }
        } else {
            match state {
                JetAIStateType::ReturningForLanding => Some(JetAIStateType::LandingAwaitClearance),
                JetAIStateType::TakingOffAwaitClearance => Some(JetAIStateType::TakingOff),
                JetAIStateType::TakingOff => None,
                JetAIStateType::LandingAwaitClearance => {
                    Some(JetAIStateType::OrientForParkingPlace)
                }
                JetAIStateType::OrientForParkingPlace => Some(JetAIStateType::Landing),
                JetAIStateType::Landing => Some(JetAIStateType::ReloadAmmo),
                JetAIStateType::ReloadAmmo => None,
                JetAIStateType::ReturnToDeadAirfield => Some(JetAIStateType::CirclingDeadAirfield),
                JetAIStateType::CirclingDeadAirfield => None,
                JetAIStateType::TaxiFromHangar => None,
                JetAIStateType::TaxiToTakeoff
                | JetAIStateType::PauseBeforeTakeoff
                | JetAIStateType::TaxiFromLanding => None,
            }
        }
    }

    fn next_state_failure(&self, state: JetAIStateType) -> Option<JetAIStateType> {
        if self.needs_runway {
            match state {
                JetAIStateType::ReturningForLanding => Some(JetAIStateType::ReturnToDeadAirfield),
                JetAIStateType::ReturnToDeadAirfield => Some(JetAIStateType::ReturnToDeadAirfield),
                _ => None,
            }
        } else {
            match state {
                JetAIStateType::ReturningForLanding => Some(JetAIStateType::ReturnToDeadAirfield),
                JetAIStateType::ReturnToDeadAirfield => Some(JetAIStateType::ReturnToDeadAirfield),
                _ => None,
            }
        }
    }

    fn on_enter(
        &mut self,
        ai: &mut UnitAiStateLoan<'_, '_>,
        driver: &mut AIStateMachineDriver<'_>,
        jet_ai: &mut JetAIUpdate,
    ) {
        let assume = self.state;
        match assume {
            Some(JetAIStateType::TakingOffAwaitClearance) => {
                jet_ai.set_takeoff_in_progress(true);
                jet_ai.set_landing_in_progress(false);
                jet_ai.set_allow_circling(true);
            }
            Some(JetAIStateType::LandingAwaitClearance) => {
                jet_ai.set_takeoff_in_progress(false);
                jet_ai.set_landing_in_progress(true);
                jet_ai.set_allow_circling(true);
            }
            Some(JetAIStateType::TaxiToTakeoff)
            | Some(JetAIStateType::TaxiFromLanding)
            | Some(JetAIStateType::TaxiFromHangar) => {
                self.taxi_path_issued = false;
                self.skip_current = false;
                if matches!(assume, Some(JetAIStateType::TaxiToTakeoff)) {
                    register_taxi_to_takeoff(jet_ai.object_id);
                }
                jet_ai.set_takeoff_in_progress(matches!(
                    assume,
                    Some(JetAIStateType::TaxiToTakeoff) | Some(JetAIStateType::TaxiFromHangar)
                ));
                jet_ai.set_landing_in_progress(matches!(
                    assume,
                    Some(JetAIStateType::TaxiFromLanding)
                ));
                jet_ai.set_taxi_in_progress(true);
                // C++ JetOrHeliTaxiState::onEnter TO_PARKING reloads flares (JetAIUpdate.cpp:475-483).
                if matches!(assume, Some(JetAIStateType::TaxiFromLanding)) {
                    if let Some(obj) = jet_ai.get_object() {
                        if let Ok(guard) = obj.read() {
                            reload_jet_countermeasures(&*guard);
                        }
                    }
                }
                jet_ai.set_allow_air_loco(false);
                let _ = ai.set_can_path_through_units(true);
                let _ = ai.choose_locomotor_set(LocomotorSetType::Taxiing);
                self.issue_taxi_path(ai, driver, jet_ai);
            }
            Some(JetAIStateType::PauseBeforeTakeoff) => {
                jet_ai.set_takeoff_in_progress(true);
                jet_ai.set_landing_in_progress(false);
                self.pause_until = 0;
                self.pause_transfer = 0;
                self.waited_for_taxi_id = INVALID_ID;
                self.reset_timer = false;
                self.pause_afterburners = false;
                self.skip_current = jet_ai
                    .with_producer_parking_place(|pp| {
                        let mut info = PPInfo::default();
                        if !pp.reserve_space(
                            jet_ai.object_id,
                            jet_ai.data().parking_offset,
                            &mut info,
                        ) {
                            return true;
                        }
                        if let Some(obj) = jet_ai.get_object() {
                            if let Ok(guard) = obj.read() {
                                let pos = *guard.get_position();
                                let angle =
                                    (info.runway_end.y - pos.y).atan2(info.runway_end.x - pos.x);
                                ai.set_locomotor_goal_orientation(angle);
                            }
                        }
                        false
                    })
                    .unwrap_or(true);
            }
            Some(JetAIStateType::TakingOff) | Some(JetAIStateType::Landing) => {
                let landing = matches!(assume, Some(JetAIStateType::Landing));
                self.flight_path_issued = false;
                self.landing_sound_played = false;
                self.heli_index = 0;
                self.skip_current = false;
                jet_ai.set_takeoff_in_progress(!landing);
                jet_ai.set_landing_in_progress(landing);
                jet_ai.set_allow_air_loco(true);
                let _ = ai.choose_locomotor_set(LocomotorSetType::Normal);
                if self.needs_runway {
                    ai.with_cur_locomotor_mut(&mut |loco| {
                        loco.set_max_lift(99999.0);
                        let max_speed = loco.get_max_speed_for_condition(
                            crate::locomotor::core::BodyDamageType::Pristine,
                        );
                        self.takeoff_max_lift =
                            loco.get_max_lift(crate::locomotor::core::BodyDamageType::Pristine);
                        self.takeoff_max_speed = max_speed;
                        if landing {
                            let min_speed = loco.template.min_speed;
                            loco.set_max_speed(min_speed);
                        } else {
                            loco.set_max_lift(0.0);
                        }
                        loco.set_precise_z_pos(true);
                        loco.set_ultra_accurate(true);
                    });
                    self.issue_jet_flight_path(ai, driver, jet_ai, landing);
                } else {
                    // C++ HeliTakeoffOrLandingState::onEnter (JetAIUpdate.cpp:961-1024)
                    ai.with_cur_locomotor_mut(&mut |loco| {
                        loco.set_precise_z_pos(true);
                        loco.set_ultra_accurate(true);
                    });

                    self.enter_heli_takeoff_or_landing(ai, driver, jet_ai, landing);
                }
                let producer = jet_ai.producer_object();
                let _ = ai.ignore_obstacle(
                    producer
                        .as_ref()
                        .and_then(|a| a.read().ok().map(|g| g.get_id())),
                );
            }
            Some(JetAIStateType::OrientForParkingPlace) => {
                // C++ JetOrHeliParkOrientState::onEnter skips helipads (JetAIUpdate.cpp:1150-1153).
                let is_helipad = jet_ai
                    .with_object(|guard| guard.is_kind_of(KindOf::ProducedAtHelipad))
                    .unwrap_or(false);
                self.skip_current = is_helipad;
                if !is_helipad {
                    jet_ai.set_takeoff_in_progress(false);
                    jet_ai.set_landing_in_progress(true);
                    let producer = jet_ai.producer_object();
                    let _ = ai.ignore_obstacle(
                        producer
                            .as_ref()
                            .and_then(|a| a.read().ok().map(|g| g.get_id())),
                    );
                }
            }
            Some(JetAIStateType::ReloadAmmo) => {
                jet_ai.set_takeoff_in_progress(false);
                jet_ai.set_landing_in_progress(false);
                jet_ai.set_use_special_return_loco(false);
                let mut duration = 0;
                if let Some(obj) = jet_ai.get_object() {
                    if let Ok(guard) = obj.read() {
                        for slot_index in 0..WEAPONSLOT_COUNT {
                            let slot = match slot_index {
                                0 => crate::weapon::WeaponSlotType::Primary,
                                1 => crate::weapon::WeaponSlotType::Secondary,
                                _ => crate::weapon::WeaponSlotType::Tertiary,
                            };
                            let Some(weapon) = guard.get_weapon_in_weapon_slot(slot) else {
                                continue;
                            };
                            let remaining = weapon.get_remaining_ammo();
                            let clip_size = weapon.get_template().clip_size.max(0) as u32;
                            let mut reload_time =
                                weapon.get_clip_reload_time(guard.get_id()).max(0) as u32;
                            if clip_size > 0 {
                                let needed = clip_size.saturating_sub(remaining);
                                reload_time = reload_time.saturating_mul(needed) / clip_size.max(1);
                            }
                            duration = duration.max(reload_time);
                        }
                    }
                }
                self.rearm = Some(AirfieldRearm::begin(TheGameLogic::get_frame(), duration));
            }
            Some(JetAIStateType::ReturningForLanding) => {
                let _ = ai.set_adjusts_destination(false);
            }
            Some(JetAIStateType::ReturnToDeadAirfield) => {
                let _ = ai.set_adjusts_destination(true);
            }
            Some(JetAIStateType::CirclingDeadAirfield) => {
                self.circling_airfield_search = AirfieldSearchCadence::begin();
                if let Some(obj) = jet_ai.get_object() {
                    if let Ok(guard) = obj.read() {
                        if let Some(mut sound) =
                            guard.get_template().get_per_unit_sound("VoiceLowFuel")
                        {
                            sound.set_object_id(jet_ai.object_id);
                            if let Some(audio) = TheAudio::of_object(&guard) {
                                audio.add_audio_event(&sound);
                            }
                        }
                    }
                }
            }
            _ => {}
        }
    }

    fn on_exit(
        &mut self,
        state: JetAIStateType,
        ai: &mut UnitAiStateLoan<'_, '_>,
        driver: &mut AIStateMachineDriver<'_>,
        jet_ai: &mut JetAIUpdate,
    ) {
        match state {
            JetAIStateType::TakingOffAwaitClearance | JetAIStateType::LandingAwaitClearance => {
                jet_ai.set_takeoff_in_progress(false);
                jet_ai.set_landing_in_progress(false);
                jet_ai.set_allow_circling(false);
            }
            JetAIStateType::TaxiToTakeoff
            | JetAIStateType::TaxiFromLanding
            | JetAIStateType::TaxiFromHangar => {
                unregister_taxi_to_takeoff(jet_ai.object_id);
                ai.with_cur_locomotor_mut(&mut |loco| {
                    loco.set_precise_z_pos(false);
                    loco.set_ultra_accurate(false);
                    loco.set_allow_invalid_position(false);
                });
                jet_ai.set_takeoff_in_progress(false);
                jet_ai.set_landing_in_progress(false);
                jet_ai.set_taxi_in_progress(false);
                let _ = ai.set_can_path_through_units(false);
            }
            JetAIStateType::PauseBeforeTakeoff => {
                jet_ai.set_takeoff_in_progress(false);
                jet_ai.set_landing_in_progress(false);
            }
            JetAIStateType::TakingOff | JetAIStateType::Landing => {
                jet_ai.set_takeoff_in_progress(false);
                jet_ai.set_landing_in_progress(false);
                if let Some(obj) = jet_ai.get_object() {
                    if let Ok(mut guard) = obj.write() {
                        if self.needs_runway {
                            jet_ai.friend_enable_afterburners(&mut guard, false);
                        }
                        let dead = guard.is_effectively_dead();
                        drop(guard);
                        let needs_runway = self.needs_runway;
                        let takeoff_max_lift = self.takeoff_max_lift;
                        let takeoff_max_speed = self.takeoff_max_speed;
                        ai.with_cur_locomotor_mut(&mut |loco| {
                            loco.set_precise_z_pos(false);
                            loco.set_ultra_accurate(false);
                            if !dead {
                                if needs_runway && takeoff_max_lift > 0.0 {
                                    loco.set_max_lift(takeoff_max_lift);
                                } else if !needs_runway {
                                    loco.set_max_lift(99999.0);
                                }
                            }
                            if needs_runway && takeoff_max_speed > 0.0 {
                                loco.set_max_speed(takeoff_max_speed);
                            }
                        });
                    }
                }
                let _ = ai.ignore_obstacle(None);
                if !self.needs_runway {
                    // C++ HeliTakeoffOrLandingState::onExit (JetAIUpdate.cpp:1089-1124)
                    if matches!(state, JetAIStateType::Landing) {
                        jet_ai.set_allow_air_loco(false);
                        let _ = ai.choose_locomotor_set(LocomotorSetType::Taxiing);
                    } else if !jet_ai.keeps_parking_space_when_airborne() {
                        let _ = jet_ai.with_producer_parking_place(|pp| {
                            pp.release_space(jet_ai.object_id);
                        });
                    }
                } else {
                    // C++ JetTakeoffOrLandingState::onExit (JetAIUpdate.cpp:866-904)
                    if matches!(state, JetAIStateType::TakingOff)
                        && !jet_ai.keeps_parking_space_when_airborne()
                    {
                        let _ = jet_ai.with_producer_parking_place(|pp| {
                            pp.release_space(jet_ai.object_id);
                        });
                    }
                    let _ = jet_ai.with_producer_parking_place(|pp| {
                        pp.release_runway(jet_ai.object_id);
                    });
                }
            }
            JetAIStateType::OrientForParkingPlace => {
                jet_ai.set_takeoff_in_progress(false);
                jet_ai.set_landing_in_progress(false);
                let _ = ai.ignore_obstacle(None);
            }
            JetAIStateType::ReloadAmmo => {
                jet_ai.set_takeoff_in_progress(false);
                jet_ai.set_landing_in_progress(false);
            }
            _ => {}
        }
    }

    fn on_update(
        &mut self,
        state: JetAIStateType,
        ai: &mut UnitAiStateLoan<'_, '_>,
        driver: &mut AIStateMachineDriver<'_>,
        jet_ai: &mut JetAIUpdate,
    ) -> crate::state_machine::StateReturnType {
        use crate::state_machine::StateReturnType;
        let Some(obj) = jet_ai.get_object() else {
            return StateReturnType::Failure;
        };
        if let Ok(guard) = obj.read() {
            if guard.is_effectively_dead() {
                return StateReturnType::Failure;
            }
        }

        match state {
            JetAIStateType::TakingOffAwaitClearance | JetAIStateType::LandingAwaitClearance => {
                if !self.needs_runway {
                    return StateReturnType::Success;
                }
                let landing = state == JetAIStateType::LandingAwaitClearance;
                let mut take_taxi_path: Option<Vec<Coord3D>> = None;
                let Some(result) = jet_ai.with_producer_parking_place(|pp| {
                    let mut info = PPInfo::default();
                    if !pp.reserve_space(jet_ai.object_id, jet_ai.data().parking_offset, &mut info) {
                        return StateReturnType::Failure;
                    }
                    if pp.reserve_runway(jet_ai.object_id, landing) {
                        return StateReturnType::Success;
                    }
                    if let Some(obj) = jet_ai.get_object() {
                        if let Ok(guard) = obj.read() {
                            if guard.test_status(ObjectStatusTypes::DeckHeightOffset) && !landing {
                                let mut best_pos = Coord3D::ZERO;
                                if pp.calc_best_parking_assignment(
                                    jet_ai.object_id,
                                    &mut best_pos,
                                    None,
                                    None,
                                ) {
                                    let mut path = Vec::new();
                                    if let Ok(guard) = obj.read() {
                                        path.push(*guard.get_position());
                                    }
                                    path.push(best_pos);
                                    take_taxi_path = Some(path);
                                }
                            }
                        }
                    }
                    StateReturnType::Continue
                }) else {
                    return StateReturnType::Success;
                };
                if let Some(path) = take_taxi_path.take() {
                    jet_ai.set_taxi_in_progress(true);
                    jet_ai.set_allow_air_loco(false);
                    let _ = ai.choose_locomotor_set(LocomotorSetType::Taxiing);
                    ai.with_cur_locomotor_mut(&mut |loco| {
                        loco.set_allow_invalid_position(true);
                        loco.set_ultra_accurate(true);
                        loco.set_precise_z_pos(true);
                    });
                    let producer = jet_ai.producer_object();
                    let _ = ai.ignore_obstacle(
                        producer
                            .as_ref()
                            .and_then(|a| a.read().ok().map(|g| g.get_id())),
                    );
                    let mut params = AiCommandParams::new(
                        AiCommandType::FollowPath,
                        crate::ai::CommandSourceType::FromAi,
                    );
                    params.coords = path;
                    let _ = ai.execute_command_native(&params, driver);
                }

                ai.set_locomotor_goal_none();
                result
            }
            JetAIStateType::TaxiToTakeoff
            | JetAIStateType::TaxiFromLanding
            | JetAIStateType::TaxiFromHangar => {
                if self.skip_current {
                    return StateReturnType::Success;
                }
                if !self.taxi_path_issued {
                    self.issue_taxi_path(ai, driver, jet_ai);
                }
                if matches!(
                    state,
                    JetAIStateType::TaxiFromLanding | JetAIStateType::TaxiFromHangar
                ) {
                    let _ = jet_ai.with_producer_parking_place(|pp| {
                        let mut best_pos = Coord3D::ZERO;
                        if pp.calc_best_parking_assignment(
                            jet_ai.object_id,
                            &mut best_pos,
                            None,
                            None,
                        ) {
                            let _ = ai.append_goal_position_to_path(&best_pos);
                        }
                    });
                }
                if ai.is_idle_with_parent_state(driver.is_idle()) {
                    return StateReturnType::Success;
                }
                StateReturnType::Continue
            }
            JetAIStateType::PauseBeforeTakeoff => {
                if self.skip_current {
                    return StateReturnType::Success;
                }
                if self.find_waiter(jet_ai) {
                    return StateReturnType::Continue;
                }
                let now = TheGameLogic::get_frame();
                if !self.reset_timer {
                    self.pause_until = now.saturating_add(jet_ai.data().takeoff_pause.max(1));
                    if self.waited_for_taxi_id == INVALID_ID {
                        self.waited_for_taxi_id = jet_ai.object_id;
                        self.pause_transfer = now.saturating_add(1);
                    } else {
                        self.pause_transfer = now.saturating_add(2);
                    }
                    self.reset_timer = true;
                }
                if !self.pause_afterburners {
                    if let Some(obj) = jet_ai.get_object() {
                        if let Ok(mut guard) = obj.write() {
                            jet_ai.friend_enable_afterburners(&mut guard, true);
                        }
                    }
                    self.pause_afterburners = true;
                }
                let _ = jet_ai.with_producer_parking_place(|pp| {
                    if now >= self.pause_transfer {
                        pp.transfer_runway_reservation_to_next_in_line_for_takeoff(
                            jet_ai.object_id,
                        );
                    }
                });
                if now >= self.pause_until {
                    return StateReturnType::Success;
                }
                StateReturnType::Continue
            }
            JetAIStateType::TakingOff | JetAIStateType::Landing => {
                let landing = state == JetAIStateType::Landing;
                if self.skip_current {
                    return StateReturnType::Success;
                }
                if !self.needs_runway {
                    return self.update_heli_takeoff_or_landing(ai, driver, jet_ai);
                }
                if landing {
                    if !self.landing_sound_played {
                        if let Ok(guard) = obj.read() {
                            let pos = *guard.get_position();
                            let mut ground_z = TheTerrainLogic::get()
                                .map(|terrain| {
                                    let layer = terrain.get_highest_layer_for_destination(&pos);
                                    terrain.get_layer_height(pos.x, pos.y, layer)
                                })
                                .unwrap_or(0.0);
                            if let Some(offset) = jet_ai.with_producer_parking_place(|pp| {
                                pp.get_landing_deck_height_offset()
                            }) {
                                ground_z += offset;
                            }
                            // C++ JetTakeoffOrLandingState::update touchdown (JetAIUpdate.cpp:818-836)
                            if pos.z - 0.25 <= ground_z {
                                if let Some(audio) = jet_ai.audio.clone() {
                                    let mut sound = AudioEventRts::with_event_name(
                                        audio.misc_audio_ini().aircraft_wheel_screech.playable_event_name(),
                                    );
                                    sound.set_position(
                                        &game_engine::common::system::geometry::Coord3D::new(
                                            pos.x, pos.y, pos.z,
                                        ),
                                    );
                                    audio.add_audio_event(&sound);
                                }
                                self.landing_sound_played = true;
                            }
                        }
                    }
                    ai.with_cur_locomotor_mut(&mut |loco| loco.set_max_lift(99999.0));
                } else {
                    let _ = jet_ai.with_producer_parking_place(|pp| {
                        pp.transfer_runway_reservation_to_next_in_line_for_takeoff(
                            jet_ai.object_id,
                        );
                        let mut info = PPInfo::default();
                        pp.calc_pp_info(jet_ai.object_id, &mut info);
                        if info.runway_takeoff_dist > 0.0 {
                            if let Some(obj) = jet_ai.get_object() {
                                let ratio = obj.read().ok().map(|guard| {
                                    let vector = info.runway_end - *guard.get_position();
                                    let dist = vector.length();
                                    let mut ratio = 1.0 - (dist / info.runway_takeoff_dist);
                                    ratio *= ratio;
                                    ratio.clamp(0.0, 1.0)
                                });
                                if let Some(ratio) = ratio {
                                    let takeoff_max_lift = self.takeoff_max_lift;
                                    ai.with_cur_locomotor_mut(&mut |loco| {
                                        if takeoff_max_lift > 0.0 {
                                            loco.set_max_lift(takeoff_max_lift * ratio);
                                        }
                                    });
                                }
                            }
                        }
                    });
                }
                if ai.is_idle_with_parent_state(driver.is_idle()) {
                    return StateReturnType::Success;
                }
                StateReturnType::Continue
            }
            JetAIStateType::OrientForParkingPlace => {
                if self.skip_current {
                    return StateReturnType::Success;
                }
                let Some(result) = jet_ai.with_producer_parking_place(|pp| {
                    let mut info = PPInfo::default();
                    if !pp.reserve_space(jet_ai.object_id, jet_ai.data().parking_offset, &mut info) {
                        return StateReturnType::Failure;
                    }
                    if let Ok(mut guard) = obj.write() {
                        const THRESH: Real = 0.001;
                        if std_angle_diff(guard.get_orientation(), info.parking_orientation).abs()
                            <= THRESH
                        {
                            return StateReturnType::Success;
                        }
                        if let Some(physics) = guard.get_physics() {
                            if let Ok(mut phys) = physics.access() {
                                phys.scrub_velocity_2d(0.0);
                            }
                        }
                        let mut hoverloc = if guard.test_status(ObjectStatusTypes::DeckHeightOffset)
                        {
                            info.runway_prep
                        } else {
                            info.parking_space
                        };
                        hoverloc.z = guard.get_position().z;
                        let _ = guard.set_position(&hoverloc);
                    }
                    ai.set_locomotor_goal_orientation(info.parking_orientation);
                    StateReturnType::Continue
                }) else {
                    return StateReturnType::Failure;
                };
                result
            }
            JetAIStateType::ReloadAmmo => {
                let now = TheGameLogic::get_frame();
                let progress = self.rearm.map_or(1.0, |rearm| rearm.clip_fraction(now));
                let mut all_done = true;
                if let Ok(mut guard) = obj.write() {
                    for slot_index in 0..WEAPONSLOT_COUNT {
                        let slot = match slot_index {
                            0 => crate::weapon::WeaponSlotType::Primary,
                            1 => crate::weapon::WeaponSlotType::Secondary,
                            _ => crate::weapon::WeaponSlotType::Tertiary,
                        };
                        let Some(weapon) = guard.get_weapon_in_slot_mut(slot) else {
                            continue;
                        };
                        weapon.set_clip_percent_full(progress, false);
                        if weapon.get_remaining_ammo()
                            != weapon.get_template().clip_size.max(0) as u32
                        {
                            all_done = false;
                        }
                    }
                }
                if all_done {
                    return StateReturnType::Success;
                }
                StateReturnType::Continue
            }
            JetAIStateType::ReturningForLanding => {
                if let Some(result) = jet_ai.with_producer_parking_place(|pp| {
                    let mut goal = Coord3D::ZERO;
                    if let Some(obj) = jet_ai.get_object() {
                        if let Ok(guard) = obj.read() {
                            if guard.is_kind_of(KindOf::ProducedAtHelipad) {
                                goal = jet_ai.landing_pos_for_helipad;
                            } else {
                                let mut info = PPInfo::default();
                                if !pp.reserve_space(
                                    jet_ai.object_id,
                                    jet_ai.data().parking_offset,
                                    &mut info,
                                ) {
                                    return StateReturnType::Failure;
                                }
                                goal = if self.needs_runway {
                                    info.runway_approach
                                } else {
                                    info.parking_space
                                };
                            }
                        }
                    }
                    // CPP JetOrHeliReturnForLandingState derives from
                    // AIInternalMoveToState; this must use the composed
                    // native helper enter path once its owner/pathfinder
                    // operation is available. It is not an AI command.
                    let _ = ai.move_registered_unit(&goal);
                    StateReturnType::Continue
                }) {
                    if matches!(result, StateReturnType::Failure) {
                        return result;
                    }
                } else {
                    // C++ JetOrHeliReturnForLandingState::onEnter (JetAIUpdate.cpp:1514-1527)
                    if let Some(obj) = jet_ai.get_object() {
                        if let Ok(mut guard) = obj.write() {
                            guard.set_producer(None);
                        }
                    }
                    if let Some(new_airfield) = jet_ai.find_suitable_airfield() {
                        if let Some(obj) = jet_ai.get_object() {
                            if let Ok(mut guard) = obj.write() {
                                if let Some(new_airfield_obj) =
                                    TheGameLogic::find_object_by_id(new_airfield)
                                {
                                    if let Ok(new_airfield_guard) = new_airfield_obj.read() {
                                        guard.set_producer(Some(&*new_airfield_guard));
                                    }
                                }
                            }
                        }
                    } else {
                        return StateReturnType::Failure;
                    }
                }
                if ai.is_idle_with_parent_state(driver.is_idle()) {
                    return StateReturnType::Success;
                }
                StateReturnType::Continue
            }
            JetAIStateType::ReturnToDeadAirfield => {
                if let Ok(_guard) = obj.read() {
                    let [x, y, z] = jet_ai.producer_location.position().unwrap_or_default();
                    let goal = Coord3D::new(x, y, z);
                    // CPP JetOrHeliReturningToDeadAirfieldState derives
                    // from AIInternalMoveToState; this must use the composed
                    // native helper enter path, not command dispatch.
                    let _ = ai.move_registered_unit(&goal);
                }
                if ai.is_idle_with_parent_state(driver.is_idle()) {
                    return StateReturnType::Success;
                }
                StateReturnType::Continue
            }
            JetAIStateType::CirclingDeadAirfield => {
                if !jet_ai.is_out_of_special_reload_ammo() {
                    if let Ok(guard) = obj.read() {
                        if guard.get_producer_id() == INVALID_ID {
                            return StateReturnType::Failure;
                        }
                    }
                }
                ai.set_locomotor_goal_none();
                let damage_rate = jet_ai.data().out_of_ammo_damage_per_second;
                if damage_rate > 0.0 {
                    if let Ok(mut guard) = obj.write() {
                        if let Some(body) = guard.get_body_module() {
                            if let Ok(body_guard) = body.lock() {
                                let max_health = body_guard.get_max_health();
                                let amount = fuel_damage_per_update(damage_rate, max_health);
                                let mut damage = DamageInfo::with_simple(
                                    amount,
                                    INVALID_ID,
                                    DamageType::Unresistable,
                                    DeathType::Normal,
                                );
                                let _ = guard.attempt_damage(&mut damage);
                            }
                        }
                    }
                }
                if self.circling_airfield_search.tick() {
                    if let Some(new_airfield) = jet_ai.find_suitable_airfield() {
                        if let Ok(mut guard) = obj.write() {
                            if let Some(new_airfield_obj) =
                                TheGameLogic::find_object_by_id(new_airfield)
                            {
                                if let Ok(new_airfield_guard) = new_airfield_obj.read() {
                                    guard.set_producer(Some(&*new_airfield_guard));
                                }
                            }
                        }
                        return StateReturnType::Success;
                    }
                }
                StateReturnType::Continue
            }
        }
    }
    fn issue_taxi_path(
        &mut self,
        ai: &mut UnitAiStateLoan<'_, '_>,
        driver: &mut AIStateMachineDriver<'_>,
        jet_ai: &mut JetAIUpdate,
    ) {
        let Some(state) = self.state else {
            return;
        };
        let Some(result) = jet_ai.with_producer_parking_place(|pp| {
            let mut info = PPInfo::default();
            if !pp.reserve_space(jet_ai.object_id, jet_ai.data().parking_offset, &mut info) {
                return false;
            }
            let (start, is_deck, reassign) = jet_ai
                .with_object(|guard| {
                    (
                        *guard.get_position(),
                        guard.test_status(ObjectStatusTypes::DeckHeightOffset),
                        guard.test_status(ObjectStatusTypes::ReassignParking),
                    )
                })
                .unwrap_or((Coord3D::ZERO, false, false));
            let taxi_locations = pp.get_taxi_locations(jet_ai.object_id).cloned();
            let creation_locations = pp.get_creation_locations(jet_ai.object_id).cloned();
            let mut best_parking = Coord3D::ZERO;
            let has_best =
                pp.calc_best_parking_assignment(jet_ai.object_id, &mut best_parking, None, None);
            let mut path = vec![start];
            match state {
                JetAIStateType::TaxiFromLanding => {
                    // C++ TO_PARKING (JetAIUpdate.cpp:517-546)
                    if is_deck {
                        if let Some(locs) = taxi_locations.as_ref() {
                            path.extend(locs.iter().copied());
                        }
                        if has_best {
                            path.push(best_parking);
                        }
                    } else {
                        path.push(info.runway_prep);
                        if let Some(intermed) = taxi_intermediate_point(&info) {
                            path.push(intermed);
                        }
                        path.push(info.parking_space);
                    }
                }
                JetAIStateType::TaxiToTakeoff => {
                    // C++ FROM_PARKING (JetAIUpdate.cpp:548-563)
                    if is_deck {
                        if info.runway_start != info.runway_prep {
                            path.push(info.runway_start);
                        }
                    } else {
                        if let Some(intermed) = taxi_intermediate_point(&info) {
                            path.push(intermed);
                        }
                        path.push(info.runway_prep);
                        path.push(info.runway_start);
                    }
                }
                JetAIStateType::TaxiFromHangar => {
                    // C++ FROM_HANGAR (JetAIUpdate.cpp:565-605)
                    if is_deck {
                        if reassign {
                            if let Some(obj) = jet_ai.get_object() {
                                if let Ok(mut guard) = obj.write() {
                                    guard.clear_status(ObjectStatusMaskType::from_status(
                                        ObjectStatusTypes::ReassignParking,
                                    ));
                                }
                            }
                            path.push(info.runway_prep);
                        } else if let Some(locs) = creation_locations.as_ref() {
                            for loc in locs.iter().skip(1) {
                                path.push(*loc);
                            }
                            path.push(info.runway_prep);
                        } else {
                            return false;
                        }
                    } else {
                        path.push(info.parking_space);
                    }
                }
                _ => {}
            }
            ai.with_cur_locomotor_mut(&mut |loco| {
                loco.set_allow_invalid_position(true);
                loco.set_ultra_accurate(true);
                loco.set_precise_z_pos(true);
            });
            let producer = jet_ai.producer_object();
            let _ = ai.ignore_obstacle(
                producer
                    .as_ref()
                    .and_then(|a| a.read().ok().map(|g| g.get_id())),
            );
            let mut params = AiCommandParams::new(
                AiCommandType::FollowPath,
                crate::ai::CommandSourceType::FromAi,
            );
            params.coords = path;
            let _ = ai.execute_command_native(&params, driver);
            true
        }) else {
            self.skip_current = true;
            return;
        };
        if !result {
            self.skip_current = true;
            return;
        }
        self.taxi_path_issued = true;
    }

    fn issue_jet_flight_path(
        &mut self,
        ai: &mut UnitAiStateLoan<'_, '_>,
        driver: &mut AIStateMachineDriver<'_>,
        jet_ai: &mut JetAIUpdate,
        landing: bool,
    ) {
        let Some(ok) = jet_ai.with_producer_parking_place(|pp| {
            let mut info = PPInfo::default();
            if !pp.reserve_space(jet_ai.object_id, jet_ai.data().parking_offset, &mut info) {
                return false;
            }
            if landing && !pp.reserve_runway(jet_ai.object_id, true) {
                return false;
            }
            let is_deck = jet_ai
                .with_object(|guard| guard.test_status(ObjectStatusTypes::DeckHeightOffset))
                .unwrap_or(false);
            let mut path = Vec::new();
            if landing {
                // C++ JetTakeoffOrLandingState::onEnter landing (JetAIUpdate.cpp:751-770)
                path.push(info.runway_approach);
                if is_deck {
                    path.push(info.runway_landing_start);
                    path.push(info.runway_landing_end);
                } else {
                    path.push(info.runway_end);
                    path.push(info.runway_start);
                }
            } else {
                let mut end = info.runway_end;
                end.z = info.runway_approach.z;
                path.push(end);
                path.push(info.runway_exit);
            }
            let mut params = AiCommandParams::new(
                AiCommandType::FollowPath,
                crate::ai::CommandSourceType::FromAi,
            );
            params.coords = path;
            let _ = ai.execute_command_native(&params, driver);
            true
        }) else {
            self.skip_current = true;
            return;
        };
        if !ok {
            self.skip_current = true;
            return;
        }
        self.flight_path_issued = true;
    }

    fn enter_heli_takeoff_or_landing(
        &mut self,
        _ai: &mut UnitAiStateLoan<'_, '_>,
        driver: &mut AIStateMachineDriver<'_>,
        jet_ai: &mut JetAIUpdate,
        landing: bool,
    ) {
        let Some(ok) = jet_ai.with_producer_parking_place(|pp| {
            let (is_helipad, pos, orient) = jet_ai
                .with_object(|guard| {
                    (
                        guard.is_kind_of(KindOf::ProducedAtHelipad),
                        *guard.get_position(),
                        guard.get_orientation(),
                    )
                })
                .unwrap_or((false, Coord3D::ZERO, 0.0));
            let mut landing_approach;
            if is_helipad {
                if landing {
                    self.heli_parking_loc = jet_ai.landing_pos_for_helipad;
                    self.heli_parking_orientation = orient;
                } else {
                    self.heli_parking_orientation = orient;
                    self.heli_parking_loc = pos;
                }
                landing_approach = self.heli_parking_loc;
                landing_approach.z +=
                    pp.get_approach_height() + pp.get_landing_deck_height_offset();
            } else {
                let mut info = PPInfo::default();
                if !pp.reserve_space(jet_ai.object_id, jet_ai.data().parking_offset, &mut info) {
                    return false;
                }
                self.heli_parking_loc = info.parking_space;
                self.heli_parking_orientation = info.parking_orientation;
                landing_approach = self.heli_parking_loc;
                landing_approach.z += info.runway_approach.z - info.runway_end.z;
            }
            if landing {
                self.heli_path[0] = landing_approach;
                self.heli_path[1] = self.heli_parking_loc;
            } else {
                self.heli_path[0] = self.heli_parking_loc;
                self.heli_path[1] = landing_approach;
            }
            self.heli_index = 0;
            true
        }) else {
            self.skip_current = true;
            return;
        };
        if !ok {
            self.skip_current = true;
        }
    }

    fn update_heli_takeoff_or_landing(
        &mut self,
        ai: &mut UnitAiStateLoan<'_, '_>,
        driver: &mut AIStateMachineDriver<'_>,
        jet_ai: &mut JetAIUpdate,
    ) -> crate::state_machine::StateReturnType {
        use crate::state_machine::StateReturnType;
        let Some(pos) = jet_ai.with_object(|guard| *guard.get_position()) else {
            return StateReturnType::Failure;
        };
        let idx = self.heli_index.clamp(0, 1) as usize;
        ai.set_locomotor_goal_position_explicit(self.heli_path[idx]);
        if calc_dist_sqr(&pos, &self.heli_path[idx]) <= 9.0 {
            self.heli_index += 1;
        }
        if self.heli_index >= 2 {
            return StateReturnType::Success;
        }
        StateReturnType::Continue
    }
}
