//! Airfield healing, docked aircraft rearm, and save/load snapshots.

use super::*;

impl GameLogic {
    /// C++ `ParkingPlaceBehavior::setHealee`.
    pub(in crate::game_logic) fn set_airfield_healee(
        &mut self,
        airfield_id: ObjectId,
        jet_id: ObjectId,
        add: bool,
    ) {
        if let Some(owner) = self.objects.get(&airfield_id).filter(|owner| owner.thing().template.docking.flight_deck.is_some()) {
            let generation = owner.display.visual_object_generation;
            if generation != 0 && self.logistics.airfields.flight_decks.get(&airfield_id).is_some_and(|state| state.owner_generation == generation) {
                self.set_flight_deck_healee(airfield_id, jet_id, add);
            }
            return;
        }
        self.logistics.airfields.healing.set_healee(airfield_id, jet_id, add, self.timing.frame);
    }

    pub(super) fn set_airfield_healee_for_jet(&mut self, jet_id: ObjectId, add: bool) {
        let airfields: Vec<ObjectId> = self
            .objects
            .get(&jet_id)
            .and_then(|jet| jet.transit.contained_by.or(jet.work.producer_id))
            .into_iter()
            .chain(self.objects.get(&jet_id).and_then(|jet| jet.aircraft.chinook_ai.as_ref())
                .and_then(|ai| ai.airfield_id).map(ObjectId))
            .chain(self.logistics.airfields.parking.airfields_for_aircraft(jet_id))
            .collect();
        for airfield_id in airfields {
            self.set_airfield_healee(airfield_id, jet_id, add);
        }
    }

    /// C++ `ChinookAIUpdate.cpp:1055` `setHealee(obj, flightStatus == CHINOOK_LANDED)`.
    fn chinook_is_landed_at_airfield(jet: &Object, airfield_id: ObjectId) -> bool {
        jet.aircraft.chinook_ai.as_ref().is_some_and(|ai| {
            ai.flight_status
                == generals_sim::chinook::ChinookFlightStatus::Landed
                && ai.airfield_id == Some(airfield_id.0)
        })
    }

    /// C++ `setHealee(jet, !ALLOW_AIR_LOCO)` — parked, taxiing, or helipad-landed.
    fn jet_should_be_airfield_healee(&self, jet: &Object, airfield_id: ObjectId) -> bool {
        if !jet.is_alive() || !Self::is_aircraft(jet) {
            return false;
        }
        if Self::chinook_is_landed_at_airfield(jet, airfield_id) {
            return true;
        }
        if Self::object_is_produced_at_helipad(jet) {
            return jet.transit.contained_by == Some(airfield_id);
        }
        if !self.airfield_has_reserved_space(airfield_id, jet.id) {
            return false;
        }
        jet.transit.contained_by == Some(airfield_id)
            || jet.aircraft.jet_ai.takeoff_in_progress
            || jet.aircraft.jet_ai.landing_in_progress
            || !jet.status.airborne_target
    }

    fn sync_airfield_healees(&mut self) {
        let mut desired: Vec<(ObjectId, ObjectId)> = Vec::new();
        let airfields: Vec<ObjectId> = self
            .objects
            .registered()
            .filter(|(_, object)| Self::has_usable_airfield_parking_behavior(object))
            .map(|(&id, _)| id)
            .collect();
        for airfield_id in airfields {
            let jet_ids: Vec<ObjectId> = self
                .objects
                .registered()
                .filter(|(_, jet)| Self::is_aircraft(jet) && jet.is_alive())
                .map(|(&id, _)| id)
                .collect();
            for jet_id in jet_ids {
                let should = self
                    .objects
                    .get(&jet_id)
                    .is_some_and(|jet| self.jet_should_be_airfield_healee(jet, airfield_id));
                if should {
                    desired.push((airfield_id, jet_id));
                }
            }
        }
        let current: Vec<_> = self.logistics.airfields.healing.registered().collect();
        for (airfield_id, jet_id) in &current {
            if !desired.contains(&(*airfield_id, *jet_id)) {
                self.set_airfield_healee(*airfield_id, *jet_id, false);
            }
        }
        for (airfield_id, jet_id) in desired {
            self.set_airfield_healee(airfield_id, jet_id, true);
        }

        // JetAIUpdate::update talks to the producer's ParkingPlace interface
        // only while the base AI is idle or in RELOAD_AMMO. A non-idle state
        // leaves the previous registration unchanged; it is not a removal.
        // ChinookAIUpdate instead uses its explicit m_airfieldForHealing.
        let deck_updates: Vec<_> = self.objects.registered().filter_map(|(&jet_id, jet)| {
            if !jet.is_alive() || !Self::is_aircraft(jet) { return None; }
            let (owner, add) = if let Some(chinook) = &jet.aircraft.chinook_ai {
                let owner = ObjectId(chinook.airfield_id?);
                let landed = chinook.flight_status == generals_sim::chinook::ChinookFlightStatus::Landed;
                let pending = chinook.pending_command.is_some();
                let full = jet.active_body_ledger.health.current == jet.active_body_ledger.health.maximum;
                (owner, landed && (pending || !full))
            } else {
                let owner = jet.work.producer_id?;
                if !matches!(jet.ai_state(), AIState::Idle | AIState::Docked)
                    && jet.airfield_rearm_ready_frame().is_none()
                { return None; }
                let helipad_done = !jet.aircraft.jet_ai.allow_air_loco && !jet.aircraft.jet_ai.has_pending_command
                    && Self::object_is_produced_at_helipad(jet)
                    && jet.active_body_ledger.health.current == jet.active_body_ledger.health.maximum;
                (owner, !jet.aircraft.jet_ai.allow_air_loco && !helipad_done)
            };
            self.objects.get(&owner)
                .filter(|carrier| carrier.thing().template.docking.flight_deck.is_some())
                .map(|_| (owner, jet_id, add))
        }).collect();
        for (owner, jet_id, add) in deck_updates {
            self.set_airfield_healee(owner, jet_id, add);
        }
    }

    #[cfg(test)]
    /// C++ ParkingPlaceBehavior heal residual for docked aircraft at airfields.
    pub(crate) fn tick_airfield_parking_heal(&mut self) -> generals_sim::GameLogicResult<()> {
        self.tick_airfield_parking_heal_with_effects(
            &mut crate::game_logic::ScriptPresentationEffects::default(),
        )
    }

    pub(crate) fn tick_airfield_parking_heal_with_hints(
        &mut self,
        has_aircraft: bool,
        has_airfield: bool,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        self.apply_pending_helipad_exits(presentation_effects);
        self.tick_heli_takeoff_or_landing_with_effects(presentation_effects)?;
        self.tick_flight_decks_with_effects(presentation_effects)?;
        if has_airfield || has_aircraft || self.logistics.airfields.healing.registered().next().is_some() {
            self.sync_airfield_healees();
            self.pulse_airfield_healees_with_effects(presentation_effects)?;
        }
        if !has_aircraft {
            return Ok(());
        }
        self.tick_airfield_docked_aircraft_rearm_with_effects(presentation_effects)
    }

    #[cfg(test)]
    pub(crate) fn tick_airfield_parking_heal_with_effects(
        &mut self,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        self.apply_pending_helipad_exits(presentation_effects);
        self.tick_heli_takeoff_or_landing_with_effects(presentation_effects)?;
        self.tick_flight_decks_with_effects(presentation_effects)?;
        self.sync_airfield_healees();
        self.pulse_airfield_healees_with_effects(presentation_effects)?;
        self.tick_airfield_docked_aircraft_rearm_with_effects(presentation_effects)
    }

    fn tick_airfield_docked_aircraft_rearm_with_effects(
        &mut self,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        use generals_sim::combat::countermeasures::aircraft_has_countermeasures_upgrade;
        // Rearm / CM reload for docked aircraft. Helos skip hangar stalls.
        let jet_ids: Vec<ObjectId> = self
            .objects
            .registered()
            .filter(|(_, o)| {
                o.transit.contained_by.is_some()
                    && o.ai_state() == AIState::Docked
                    && (o.is_kind_of(KindOf::Aircraft) || o.identity.object_type == ObjectType::Aircraft)
                    && o.is_alive()
                    && (o.needs_return_to_base_rearm()
                        || o.airfield_rearm_ready_frame().is_some()
                        || aircraft_has_countermeasures_upgrade(&o.armament.upgrades.applied_upgrades))
            })
            .map(|(id, _)| *id)
            .collect();
        for jid in jet_ids {
            let (airfield_id, has_cm, helipad) = {
                let Some(jet) = self.objects.get(&jid) else {
                    continue;
                };
                let Some(af_id) = jet.transit.contained_by else {
                    continue;
                };
                (
                    af_id,
                    aircraft_has_countermeasures_upgrade(&jet.armament.upgrades.applied_upgrades),
                    Self::object_is_produced_at_helipad(jet),
                )
            };
            if !self.normalize_airfield_parking_spaces(airfield_id) {
                continue;
            }
            if !helipad && !self.airfield_has_reserved_space(airfield_id, jid) {
                continue;
            }
            if has_cm {
                self.special_ops.countermeasures.reload_at_airfield(jid);
            }
            self.snapshot_jet_producer_location(jid);
            if let Some(jet) = self.objects.get_mut(&jid) {
                jet.begin_parked_airfield_rearm(self.timing.frame);
                let _ = jet.tick_parked_airfield_rearm(self.timing.frame);
            }
        }
        self.tick_helipad_repaired_auto_takeoff_with_effects(presentation_effects);
        Ok(())
    }

    /// C++ `ParkingPlaceBehavior::update` 5 Hz `attemptHealing` pulse.
    #[cfg(test)]
    pub(super) fn pulse_airfield_healees(&mut self) -> generals_sim::GameLogicResult<()> {
        self.pulse_airfield_healees_with_effects(
            &mut crate::game_logic::ScriptPresentationEffects::default(),
        )
    }

    fn pulse_airfield_healees_with_effects(
        &mut self,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        let now = self.timing.frame;
        let airfields: Vec<_> = self.logistics.airfields.healing.owners().collect();
        for airfield_id in airfields {
            let Some(healees) = self.logistics.airfields.healing.take_due_pulse(airfield_id, now) else {
                continue;
            };
            let heal_per_sec = self
                .objects
                .get(&airfield_id)
                .and_then(|airfield| airfield.thing().template.docking.parking_place.as_ref())
                .map(|metadata| metadata.heal_amount_per_second)
                .unwrap_or(0.0);
            let amount = HEAL_RATE_FRAMES as f32 * heal_per_sec * LOGIC_FRAME_TIMESTEP;
            let mut dead = Vec::new();
            for jet_id in healees {
                let Some(jet) = self.objects.get(&jet_id) else {
                    dead.push(jet_id);
                    continue;
                };
                if !jet.is_alive() {
                    dead.push(jet_id);
                    continue;
                }
                if amount > 0.0 && jet.active_body_ledger.health.current + 1e-3 < jet.active_body_ledger.health.maximum {
                    // CPP ParkingPlaceBehavior684 calls Body::attemptHealing.
                    self.apply_owned_healing_with_effects(
                        jet_id,
                        amount,
                        Some(airfield_id),
                        presentation_effects,
                    )?;
                }
            }
            for jet_id in dead {
                self.set_airfield_healee(airfield_id, jet_id, false);
            }
        }
        Ok(())
    }

    pub(crate) fn snapshot_airfield_healing(&self) -> Vec<AirfieldHealing> {
        self.logistics.airfields.healing.snapshot()
    }

    pub(crate) fn restore_airfield_healing(&mut self, rows: &[AirfieldHealing]) {
        self.logistics.airfields.healing.restore_validated(rows);
    }

    pub(crate) fn snapshot_airfield_parking_spaces(
        &self,
    ) -> Vec<generals_sim::airfield_parking::AirfieldParkingReservations> {
        self.logistics.airfields.parking.snapshot()
    }

    pub(crate) fn restore_airfield_parking_spaces(
        &mut self,
        rows: &[generals_sim::airfield_parking::AirfieldParkingReservations],
    ) {
        self.logistics.airfields.parking.restore(rows);
    }

    pub(crate) fn snapshot_helipad_motions(&self) -> Vec<HelipadMotionSnapshot> {
        self.logistics.airfields.helipad_motion
            .snapshot()
            .into_iter()
            .filter(|row| self.objects.get(&row.aircraft).is_some_and(Object::is_alive))
            .collect()
    }

    pub(crate) fn restore_helipad_motions(&mut self, rows: &[HelipadMotionSnapshot]) {
        self.logistics.airfields.helipad_motion.restore(rows);
    }

    pub(crate) fn snapshot_airfield_runways(
        &self,
    ) -> Vec<generals_sim::airfield_runways::AirfieldRunwayReservations> {
        self.logistics.airfields.runways.snapshot()
    }

    pub(crate) fn restore_airfield_runways(
        &mut self,
        rows: &[generals_sim::airfield_runways::AirfieldRunwayReservations],
    ) {
        self.logistics.airfields.runways.restore(rows);
    }
}
