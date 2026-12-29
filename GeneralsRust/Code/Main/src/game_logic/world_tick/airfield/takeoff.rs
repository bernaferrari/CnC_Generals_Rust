//! Airfield runway queues, takeoff taxi/launch, and clear checks.

use super::*;

impl GameLogic {
    /// Only a jet with a runway and a stall, or an active departure, can
    /// defer a flight order. Map-placed aircraft and helipads fly directly.
    pub(crate) fn needs_runway_departure(&self, id: ObjectId) -> bool {
        let Some(jet) = self.objects.get(&id) else { return false };
        if !jet.is_runway_jet() || Self::object_is_produced_at_helipad(jet) {
            return false;
        }
        if jet.aircraft.jet_ai.taxi_to_takeoff || jet.aircraft.jet_ai.takeoff_in_progress {
            return true;
        }
        let Some(field_id) = jet.transit.contained_by else { return false };
        let Some(field) = self.objects.get(&field_id) else { return false };
        Self::has_usable_airfield_parking_behavior(field)
            && field.thing().template.docking.parking_place.as_ref()
                .and_then(|p| p.runway_count()).is_some_and(|count| count > 0)
            && self.airfield_parking_runway_column(field_id, id).is_some()
    }

    /// During taxi and roll, replace only the deferred order.
    pub(crate) fn defer_runway_order(
        &mut self,
        id: ObjectId,
        order: crate::game_logic::object::HostJetPendingResume,
    ) -> bool {
        if !self.needs_runway_departure(id) {
            return false;
        }
        let jet = self.objects.get_mut(&id).expect("checked jet");
        jet.aircraft.jet_ai.pending_resume = order;
        jet.aircraft.jet_ai.pending_enter_airfield = None;
        jet.aircraft.jet_ai.has_pending_command = true;
        jet.aircraft.jet_ai.allow_interrupt_for_reload = false;
        jet.aircraft.jet_ai.return_to_base_frame = 0;
        true
    }

    fn ensure_airfield_runway_queues(&mut self, airfield_id: ObjectId) -> Option<usize> {
        let runway_count = self
            .objects
            .get(&airfield_id)
            .filter(|object| Self::has_usable_airfield_parking_behavior(object))
            .and_then(|object| object.thing().template.docking.parking_place.as_ref())
            .and_then(|metadata| metadata.runway_count())?;
        if runway_count == 0 {
            return None;
        }
        self.logistics.airfields.runways.ensure_layout(airfield_id, runway_count);
        Some(runway_count)
    }

    fn airfield_parking_runway_column(
        &self,
        airfield_id: ObjectId,
        jet_id: ObjectId,
    ) -> Option<usize> {
        let spaces = self.logistics.airfields.parking.stalls(airfield_id)?;
        let index = spaces
            .iter()
            .position(|space| space.object_id == Some(jet_id))?;
        let cols = self
            .objects
            .get(&airfield_id)
            .and_then(|object| object.thing().template.docking.parking_place.as_ref())
            .and_then(|metadata| usize::try_from(metadata.num_cols).ok())
            .filter(|&cols| cols > 0)?;
        Some(index % cols)
    }

    #[cfg(test)]
    pub(super) fn jet_holds_airfield_runway(&self, airfield_id: ObjectId, jet_id: ObjectId) -> bool {
        self.logistics.airfields.runways.slots(airfield_id)
            .iter()
            .any(|slot| slot.occupant == Some(jet_id))
    }

    /// C++ `ParkingPlaceBehavior::transferRunwayReservationToNextInLineForTakeoff`.
    pub(crate) fn transfer_runway_reservation_to_next_in_line(&mut self, jet_id: ObjectId) {
        self.logistics.airfields.runways.transfer_to_next(jet_id);
    }

    /// C++ ParkingPlaceBehavior::transferRunwayReservationToNext / reserve.
    ///
    /// Returns runway index when a free runway is reserved for `jet_id`.
    pub(crate) fn reserve_airfield_runway(
        &mut self,
        airfield_id: ObjectId,
        jet_id: ObjectId,
    ) -> Option<usize> {
        self.reserve_airfield_runway_ex(airfield_id, jet_id, false)
    }

    /// C++ `ParkingPlaceBehavior::reserveRunway(id, forLanding)`.
    pub(super) fn reserve_airfield_runway_ex(
        &mut self,
        airfield_id: ObjectId,
        jet_id: ObjectId,
        for_landing: bool,
    ) -> Option<usize> {
        let _ = self.ensure_airfield_runway_queues(airfield_id)?;
        // C++ ParkingPlaceBehavior keeps m_spaces live for every docked
        // aircraft (buildInfo/purgeDead run before reserveRunway), so a
        // docked jet always has a stall→runway mapping. Rebuild the host
        // table the same way before the column lookup.
        self.normalize_airfield_parking_spaces(airfield_id);
        if let Some(index) = self.logistics.airfields.runways.slots(airfield_id)
            .iter().position(|slot| slot.occupant == Some(jet_id))
        {
            return Some(index);
        }
        // C++: no stall → DEBUG_CRASH and false. Never first-free across columns.
        let column = self.airfield_parking_runway_column(airfield_id, jet_id)?;
        let slot = self.logistics.airfields.runways.slots_mut(airfield_id).get_mut(column)?;
        slot.reserve(jet_id, for_landing).then_some(column)
    }

    /// Release any runway held by this jet (all airfields).
    pub(crate) fn release_airfield_runway_for_jet(&mut self, jet_id: ObjectId) {
        self.logistics.airfields.runways.release_aircraft(jet_id);
    }

    #[cfg(test)]
    /// Count reserved runways at airfield.
    pub(crate) fn airfield_runway_reserved_count(&self, airfield_id: ObjectId) -> usize {
        self.logistics.airfields.runways.slots(airfield_id)
            .iter().filter(|slot| slot.occupant.is_some()).count()
    }

    #[cfg(test)]
    /// C++ JetAIUpdate runway takeoff: reserve runway, taxi to prep, then climb.
    ///
    /// Returns false when HasRunways and all runways are busy (jet stays docked).
    pub(crate) fn try_runway_takeoff_from_airfield(&mut self, jet_id: ObjectId) -> bool {
        self.try_runway_takeoff_from_airfield_with_effects(jet_id, &mut Default::default())
    }
    pub(crate) fn try_runway_takeoff_from_airfield_with_effects(
        &mut self,
        jet_id: ObjectId,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> bool {
        let pose_frame = self.timing.frame;
        use crate::game_logic::host_dock_contain_exit_heal::PARKING_PLACE_RUNWAY_PREP_SPACING;
        let (af_id, producer_birth, metadata, airfield_position) = {
            let Some(jet) = self.objects.get(&jet_id) else {
                return false;
            };
            if !Self::is_aircraft(jet) {
                return false;
            }
            let parked = jet.is_parked_at_airfield() || jet.transit.contained_by.is_some();
            if !parked {
                // Already free — still clear any stale reservation.
                self.release_airfield_runway_for_jet(jet_id);
                return true;
            }
            let Some(af_id) = jet.transit.contained_by else {
                return false;
            };
            let Some(airfield) = self
                .objects
                .get(&af_id)
                .filter(|airfield| Self::has_usable_airfield_parking_behavior(airfield))
            else {
                return false;
            };
            let Some(metadata) = airfield.thing().template.docking.parking_place.clone() else {
                return false;
            };
            (
                af_id,
                std::sync::Arc::downgrade(&airfield.display.visual_draw_identity_token),
                metadata,
                airfield.get_position(),
            )
        };
        if !metadata.has_runways || metadata.runway_count().unwrap_or(0) == 0 {
            let parking = self.objects.get(&jet_id).map(|jet| jet.get_position());
            let is_heli = self
                .objects
                .get(&jet_id)
                .is_some_and(Self::object_is_produced_at_helipad);
            if let Some(start) = parking.filter(|_| !is_heli) {
                let mut end = start;
                end.y = end.y.max(airfield_position.y + metadata.landing_deck_height_offset
                    + metadata.approach_height);
                if !self.airfield_transfer_clear(jet_id, Some(af_id), end) {
                    return false;
                }
            }
            let released = self.launch_jet_from_airfield_parking(jet_id);
            if released {
                if is_heli {
                    if let Some(parking) = parking {
                        if !self.set_owned_object_position_with_effects(
                            jet_id, parking, pose_frame, effects,
                        ) || !self.airfield_producer_is_current(af_id, &producer_birth)
                        {
                            return false;
                        }
                        let approach = Self::helipad_approach_from_parking(
                            parking,
                            metadata.approach_height,
                            metadata.landing_deck_height_offset,
                        );
                        self.begin_heli_takeoff_or_landing(jet_id, af_id, parking, approach, false);
                    }
                } else if let Some(jet) = self.objects.get(&jet_id) {
                    let mut position = jet.get_position();
                    position.y = position.y.max(
                        airfield_position.y
                            + metadata.landing_deck_height_offset
                            + metadata.approach_height,
                    );
                    if !self.set_owned_object_position_with_effects(
                        jet_id, position, pose_frame, effects,
                    ) || !self.airfield_producer_is_current(af_id, &producer_birth)
                    {
                        return false;
                    }
                }
            }
            return released;
        }

        let Some(runway_idx) = self.reserve_airfield_runway(af_id, jet_id) else {
            // All runways busy — remain docked this frame.
            return false;
        };
        let ppinfo = self.calc_airfield_pp_info(af_id, jet_id, effects.pristine_bones);
        let jet_pos = self
            .objects
            .get(&jet_id)
            .map(|jet| jet.get_position())
            .unwrap_or(airfield_position);
        let (taxi, runway_end, runway_dist) = if let Some(info) = ppinfo {
            let mut path = Vec::new();
            let hangar_to_park = horiz_dist_sq(info.hangar_internal, info.parking_space) > 1.0;
            let at_parking = horiz_dist_sq(jet_pos, info.parking_space) <= 12.0 * 12.0;
            // C++ FROM_HANGAR then FROM_PARKING (intermediate + prep + start).
            if hangar_to_park && !at_parking {
                path.push(info.parking_space);
            }
            if let Some(inter) = taxi_intermediate_point(&info) {
                path.push(inter);
            }
            path.push(info.runway_prep);
            path.push(info.runway_start);
            (path, info.runway_end, info.runway_takeoff_dist.max(1.0))
        } else {
            let runway_count = metadata.runway_count().unwrap_or(1);
            let mut prep = airfield_position;
            prep.x += (runway_idx as f32 - (runway_count.saturating_sub(1) as f32 * 0.5))
                * PARKING_PLACE_RUNWAY_PREP_SPACING;
            prep.y += metadata.landing_deck_height_offset;
            (vec![prep], prep, 80.0)
        };
        let dest = *taxi.last().unwrap_or(&airfield_position);
        let waited = self.logistics.airfields.runways.slots(af_id).get(runway_idx)
            .is_some_and(|slot| slot.was_in_line);
        // C++ taxi is ground SET_TAXIING — do not lift to ApproachHeight yet.
        if !self.airfield_transfer_clear(jet_id, Some(af_id), jet_pos.with_y(dest.y)) {
            self.release_airfield_runway_for_jet(jet_id);
            return false;
        }
        if !self.uncontain_jet_for_ground_taxi(jet_id) {
            self.release_airfield_runway_for_jet(jet_id);
            return false;
        }
        let Some(mut pos) = self.objects.get(&jet_id).map(|jet| jet.get_position()) else {
            return false;
        };
        pos.y = dest.y;
        if !self.set_owned_object_position_with_effects(jet_id, pos, pose_frame, effects)
            || !self.airfield_producer_is_current(af_id, &producer_birth)
        {
            return false;
        }
        if let Some(jet) = self.objects.get_mut(&jet_id) {
            // The generic path owner preserves Docked and Guarding states.
            // Taxi owns movement until the pending flight command is replayed.
            jet.set_ai_state(
                AIState::Moving,
                self.timing.frame,
                &mut crate::game_logic::ObjectAudio::queue(&mut self.queued_audio_events),
            );
            jet.arm_jet_taxi_to_takeoff_in(
                dest,
                runway_end,
                runway_dist,
                waited,
                self.rules.combat_rules.locomotor_definitions.receiving(),
            );
        }
        if horiz_dist_sq(jet_pos, dest) <= 12.0 * 12.0 {
            self.begin_pause_after_taxi_to_runway(jet_id, effects.pristine_bones);
            return true;
        }
        self.install_runway_route(jet_id, taxi);
        true
    }

    /// The apron and strip are inside the producer's blocked footprint.
    /// Follow its authored points, including the taxi corners, without
    /// sending them to ground A* or adjusting them to a nearby free cell.
    /// The movement pass still sweeps against other units and structures.
    pub(super) fn install_runway_route(&mut self, id: ObjectId, mut points: Vec<glam::Vec3>) {
        let Some(&goal) = points.last() else { return };
        self.note_move_to_request_path(id);
        let Some(jet) = self.objects.get_mut(&id) else { return };
        let start = jet.get_position();
        jet.motion.navigation.requested_destination = Some(goal);
        jet.motion.navigation.pending_quick_path_goal = false;
        jet.motion.blocking.retry_path = false;
        jet.motion.blocking.try_one_more_repath = false;
        // apply_computed_unit_path expects node zero to be the origin.
        points.insert(0, start);
        points.dedup();
        let route = self.route_for_points(points);
        if self.apply_computed_unit_path(id, start, goal, route, false) {
            self.start_move_sound(id);
        }
    }

    /// Release runway reservations once jets are clear of the airfield.
    pub(crate) fn tick_airfield_runway_clear(&mut self) {
        use crate::game_logic::host_dock_contain_exit_heal::PARKING_PLACE_RUNWAY_CLEAR_DIST;
        let clear_sq = PARKING_PLACE_RUNWAY_CLEAR_DIST * PARKING_PLACE_RUNWAY_CLEAR_DIST;
        let mut to_clear: Vec<(ObjectId, usize, bool)> = Vec::new();
        let airfields: Vec<ObjectId> = self.logistics.airfields.runways.ids().collect();
        for af_id in airfields {
            let af_pos = match self.objects.get(&af_id) {
                Some(o) if Self::has_usable_airfield_parking_behavior(o) => o.get_position(),
                _ => {
                    self.logistics.airfields.runways.remove(af_id);
                    continue;
                }
            };
            for (idx, slot) in self.logistics.airfields.runways.slots(af_id).iter().enumerate() {
                let Some(jet_id) = slot.occupant else {
                    continue;
                };
                let (clear, dead) = match self.objects.get(&jet_id) {
                    None => (true, true),
                    Some(jet) if !jet.is_alive() => (true, true),
                    Some(jet) if jet.transit.contained_by.is_some() => (true, false),
                    Some(jet) => {
                        let p = jet.get_position();
                        let dx = p.x - af_pos.x;
                        let dz = p.z - af_pos.z;
                        let d2 = dx * dx + dz * dz;
                        let far = jet.status.airborne_target && d2 >= clear_sq;
                        // C++ transfers during pause + every takeoff-roll frame.
                        (far || jet.jet_should_transfer_runway(self.timing.frame), false)
                    }
                };
                if clear {
                    to_clear.push((af_id, idx, dead));
                }
            }
        }
        for (af_id, idx, dead) in to_clear {
            if let Some(slot) = self.logistics.airfields.runways.slots_mut(af_id).get_mut(idx) {
                slot.complete_reservation(!dead);
            }
        }
    }

    /// Undock pairing for the dock-time container listing: drop the jet from
    /// the airfield's parked-aircraft list (contained_units mirror).
    fn remove_jet_from_airfield_occupants(&mut self, jet_id: ObjectId, af_hint: Option<ObjectId>) {
        let Some(af_id) = af_hint else {
            return;
        };
        let Some(airfield) = self.objects.get_mut(&af_id) else {
            return;
        };
        if let Some(building) = airfield.work.building_data.as_mut() {
            if let Some(pos) = building
                .garrisoned_units
                .iter()
                .position(|&id| id == jet_id)
            {
                building.garrisoned_units.remove(pos);
            }
        } else if let Some(pos) = airfield.transit.occupants.iter().position(|&id| id == jet_id) {
            airfield.transit.occupants.remove(pos);
        }
    }

    /// C++ JetOrHeliTaxiState::onEnter — uncontain, SET_TAXIING, stay on deck.
    fn uncontain_jet_for_ground_taxi(&mut self, jet_id: ObjectId) -> bool {
        self.set_airfield_healee_for_jet(jet_id, false);
        let af_hint = {
            let Some(jet) = self.objects.get(&jet_id) else {
                return false;
            };
            jet.transit.contained_by.or(jet.work.producer_id)
        };
        let was_parked = self
            .objects
            .get(&jet_id)
            .is_some_and(|jet| jet.is_parked_at_airfield() || jet.transit.contained_by.is_some());
        let taxi_surfaces = self
            .objects
            .get(&jet_id)
            .map(|jet| self.locomotor_surfaces_at(jet.get_position()))
            .unwrap_or(0);
        if let Some(jet) = self.objects.get_mut(&jet_id) {
            let containment_actor_id = jet.id;
            Self::set_owned_containment_in_parts(
                &mut self.objects,
                &mut self.partition_manager,
                &mut self.roster.ai_groups,
                &mut self.pathfinding_system,
                containment_actor_id,
                None,
                true,
            );
            let jet = self
                .objects
                .get_mut(&containment_actor_id)
                .expect("containment operation preserves this birth");
            jet.status.airborne_target = false;
            // C++ JetOrHeliTaxiState::onEnter: chooseLocomotorSet then
            // setUsePreciseZPos + setUltraAccurate (JetAIUpdate.cpp:615-616).
            // Bind first — apply_host_locomotor_binding clears both flags.
            jet.apply_taxiing_locomotor_set_for_surfaces_in(
                taxi_surfaces,
                self.rules.combat_rules.locomotor_definitions.receiving(),
            );
            jet.set_precise_z_and_ultra_accurate(true);
        }
        self.remove_jet_from_airfield_occupants(jet_id, af_hint);
        if let Some(af_id) = af_hint {
            self.sync_airfield_hangar_doors(af_id);
        }
        was_parked || af_hint.is_some()
    }

    // Validate the entire transfer before changing containment, healing or
    // runway state. A parked aircraft is held, so test its departing hull
    // explicitly, ignoring only the facility that owns the transfer.
    pub(super) fn airfield_transfer_clear(&self, id: ObjectId, owner: Option<ObjectId>, to: glam::Vec3) -> bool {
        let Some(jet) = self.objects.get(&id) else { return false };
        to.is_finite() && (jet.get_position() == to
            || (self.sweep_geometry(jet, to, glam::Vec3::ZERO, owner).end == to
                && self.terrain_ground_height_at(to).is_none_or(|y| to.y >= y - 0.05)))
    }

    /// C++ takeoff onExit: uncontain, keep stall when `keepsParkingSpaceWhenAirborne`.
    pub(super) fn launch_jet_from_airfield_parking(&mut self, jet_id: ObjectId) -> bool {
        let af_hint = {
            let Some(jet) = self.objects.get(&jet_id) else {
                return false;
            };
            jet.transit.contained_by.or(jet.work.producer_id)
        };
        let af_hint = af_hint.or_else(|| {
            self.logistics.airfields.parking.airfields_for_aircraft(jet_id).next()
        });
        if let Some(target) = self.objects.get(&jet_id).and_then(|jet| jet.airfield_lift_target())
            && !self.airfield_transfer_clear(jet_id, af_hint, target)
        {
            return false;
        }
        self.set_airfield_healee_for_jet(jet_id, false);
        let keep_stall = self
            .objects
            .get(&jet_id)
            .is_some_and(Self::object_keeps_parking_space_when_airborne);
        let took_off = {
            let Some(jet) = self.objects.get_mut(&jet_id) else {
                return false;
            };
            let was_parked = jet.is_parked_at_airfield() || jet.transit.contained_by.is_some();
            let (af, takeoff_position) = jet.prepare_airfield_takeoff(
                &mut crate::game_logic::ObjectAudio::queue(&mut self.queued_audio_events),
                self.timing.frame,
            );
            let _ = jet;
            if let Some(position) = takeoff_position {
                if !self.set_owned_object_position_with_effects(
                    jet_id, position, self.timing.frame, &mut Default::default(),
                ) {
                    return false;
                }
            }
            let Some(jet) = self.objects.get_mut(&jet_id) else { return false };
            let containment_actor_id = jet.id;
            Self::set_owned_containment_in_parts(
                &mut self.objects,
                &mut self.partition_manager,
                &mut self.roster.ai_groups,
                &mut self.pathfinding_system,
                containment_actor_id,
                None,
                true,
            );
            let jet = self
                .objects
                .get_mut(&containment_actor_id)
                .expect("containment operation preserves this birth");
            was_parked || af.is_some()
        };
        self.remove_jet_from_airfield_occupants(jet_id, af_hint);
        let released_from = if keep_stall {
            None
        } else {
            self.release_airfield_parking_space_for_jet(jet_id)
        };
        if let Some(af_id) = released_from.or(af_hint) {
            self.sync_airfield_hangar_doors(af_id);
        }
        took_off || released_from.is_some() || (keep_stall && af_hint.is_some())
    }

    #[cfg(test)]
    /// C++ takeoff onExit (`JetTakeoffOrLandingState` 897-900): uncontain,
    /// keep stall when `keepsParkingSpaceWhenAirborne` (default true).
    pub(crate) fn release_jet_from_airfield_parking(&mut self, jet_id: ObjectId) -> bool {
        self.launch_jet_from_airfield_parking(jet_id)
    }
}
