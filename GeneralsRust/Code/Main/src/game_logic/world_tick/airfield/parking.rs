//! Airfield parking stalls, exit-door reservations, defection, and production placement.

use super::*;
use crate::{lock_factory, read_or_recover};

impl GameLogic {
    pub(super) fn apply_pending_helipad_exits(
        &mut self,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) {
        let pose_frame = self.frame;
        let pending: Vec<(ObjectId, ObjectId)> =
            self.objects.take_airfield_pending_helipad_exits();
        for (jet_id, airfield_id) in pending {
            let Some(heli) = self.heli_park01_pose(airfield_id) else {
                continue;
            };
            let rally = self
                .objects
                .get(&airfield_id)
                .and_then(|airfield| airfield.building_data.as_ref())
                .and_then(|building| building.rally_point);
            let Some(producer_birth) = self
                .objects
                .get(&airfield_id)
                .map(|airfield| std::sync::Arc::downgrade(&airfield.visual_draw_identity_token))
            else {
                continue;
            };
            if !self
                .objects
                .get(&jet_id)
                .is_some_and(|jet| jet.is_alive() && Self::object_is_produced_at_helipad(jet))
            {
                continue;
            }
            if !self.set_owned_object_position_with_effects(jet_id, heli, pose_frame, effects)
                || !self.airfield_producer_is_current(airfield_id, &producer_birth)
            {
                continue;
            }
            let dest = rally.unwrap_or(heli);
            let _ = self.assign_unit_path(jet_id, dest, &[]);
        }
    }

    /// C++ `ParkingPlaceBehavior::defectAllParkedUnits`.
    pub(in super::super::super) fn defect_all_parked_units(
        &mut self,
        airfield_id: ObjectId,
    ) -> generals_sim::GameLogicResult<()> {
        self.defect_all_parked_units_with_effects(
            airfield_id,
            &mut crate::game_logic::ScriptPresentationEffects::default(),
        )
    }

    pub(in super::super::super) fn defect_all_parked_units_with_effects(
        &mut self,
        airfield_id: ObjectId,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        let Some(owner) = self
            .objects
            .get(&airfield_id)
            .and_then(|object| object.owner_player_id)
        else {
            return Ok(());
        };
        let Some(destination) = self.host_default_team_id(owner) else {
            return Ok(());
        };
        self.defect_parked_units_owned_with_effects(
            airfield_id,
            destination,
            crate::game_logic::host_defection_helper::DEFAULT_DEFECTION_PROTECTION_FRAMES,
            presentation_effects,
        )?;
        Ok(())
    }

    /// ParkingPlaceBehavior.cpp:575–610: preserve the caller's exact Team and
    /// detection duration for each occupied parking slot.
    pub(in crate::game_logic) fn defect_parked_units_owned(
        &mut self,
        airfield_id: ObjectId,
        destination: u32,
        frames: u32,
    ) -> generals_sim::GameLogicResult<()> {
        self.defect_parked_units_owned_with_effects(
            airfield_id,
            destination,
            frames,
            &mut crate::game_logic::ScriptPresentationEffects::default(),
        )
    }

    pub(in crate::game_logic) fn defect_parked_units_owned_with_effects(
        &mut self,
        airfield_id: ObjectId,
        destination: u32,
        frames: u32,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        let Some(spaces) = self
            .airfield_parking_spaces
            .stalls(airfield_id)
            .map(<[_]>::to_vec)
        else {
            return Ok(());
        };
        let new_owner = {
            let factory = lock_factory(&self.team_factory);
            let Some(team) = factory.instances().find_by_id(destination) else {
                return Ok(());
            };
            let owner = read_or_recover(&team).get_controlling_player_id();
            owner
        };
        let mut release = Vec::new();
        for space in &spaces {
            let Some(jet_id) = space.object_id else {
                continue;
            };
            if jet_id == airfield_id {
                continue;
            }
            let Some(jet) = self.objects.get(&jet_id) else {
                continue;
            };
            if jet.status.effectively_dead {
                continue;
            }
            // hq-yb52u / C++ ParkingPlaceBehavior.cpp:575-610 — same eligibility as
            // killAllParkedUnits: Object::isAboveTerrain + JetAI takeoff/landing
            // flags. Runway reservation alone is not takeoff/landing.
            let takeoff_or_landing =
                jet.jet_ai.takeoff_in_progress || jet.jet_ai.landing_in_progress;
            if jet.is_above_terrain() && !takeoff_or_landing {
                if jet.owner_player_id != new_owner {
                    release.push(jet_id);
                }
            } else {
                self.defect_host_object_with_effects(
                    jet_id,
                    destination,
                    frames,
                    presentation_effects,
                )?;
            }
        }
        for jet_id in release {
            let _ = self.release_airfield_parking_space_for_jet(jet_id);
            if let Some(jet) = self.objects.get_mut(&jet_id) {
                if jet.producer_id == Some(airfield_id) {
                    jet.producer_id = None;
                }
            }
        }
        Ok(())
    }

    /// Exact C++ `getPP` eligibility for the compact host path.  `FSAirfield`
    /// by itself is deliberately insufficient: C++ finds a real
    /// `ParkingPlaceBehaviorInterface`, and the host must have its authored
    /// module data before it can reserve a space.
    #[inline]
    pub(in super::super::super) fn has_usable_airfield_parking_behavior(object: &Object) -> bool {
        !object.status.effectively_dead
            && !object.status.sold
            && object.is_kind_of(KindOf::FSAirfield)
            && object.thing().template.parking_place.is_some()
    }

    /// C++ `ActionManager::canEnterObject` uses a controller-exact check for
    /// a jet entering its own airfield.  JetAI's later `findSuitableAirfield`
    /// search may use an explicitly allied airfield, but never a merely
    /// same-faction or unproven-owner object.
    fn airfield_has_exact_controller_for_jet(
        &self,
        jet_id: ObjectId,
        airfield_id: ObjectId,
    ) -> bool {
        let (Some(jet), Some(airfield)) =
            (self.objects.get(&jet_id), self.objects.get(&airfield_id))
        else {
            return false;
        };
        match (jet.owner_player_id, airfield.owner_player_id) {
            (Some(jet_owner), Some(airfield_owner)) => {
                jet_owner == airfield_owner
                    && self.player_owner_for_host_object(jet) == Some(jet_owner)
                    && self.player_owner_for_host_object(airfield) == Some(airfield_owner)
            }
            // Producer preference deliberately does not infer an exact owner
            // from a faction.  A pre-owner-save aircraft can use the explicit
            // relationship fallback below, never an arbitrary producer id.
            _ => false,
        }
    }

    /// JetAI's fallback `findSuitableAirfield` predicate.  This is separate
    /// from the producer-first controller check above: `ALLOW_ALLIES` is an
    /// explicit player relationship, not a matching USA/China/GLA faction.
    pub(crate) fn is_friendly_airfield(&self, jet_id: ObjectId, airfield_id: ObjectId) -> bool {
        let (Some(jet), Some(airfield)) =
            (self.objects.get(&jet_id), self.objects.get(&airfield_id))
        else {
            return false;
        };
        Self::has_usable_airfield_parking_behavior(airfield)
            && self.normal_enter_relationship(jet, airfield)
                == game_engine::common::game_common::Relationship::Allies
    }

    /// Authored C++ `ParkingPlaceBehavior` capacity for exactly one object.
    /// No template-name or retail `2 × 2` fallback is permitted here.
    pub(crate) fn airfield_parking_capacity(&self, airfield_id: ObjectId) -> Option<usize> {
        self.objects
            .get(&airfield_id)
            .filter(|object| Self::has_usable_airfield_parking_behavior(object))
            .and_then(|object| object.thing().template.parking_place.as_ref())
            .and_then(|metadata| metadata.capacity())
    }

    /// Keep the authored stalls in their original order and purge stale aircraft.
    pub(super) fn normalize_airfield_parking_spaces(&mut self, airfield_id: ObjectId) -> bool {
        let Some(capacity) = self.airfield_parking_capacity(airfield_id) else {
            self.airfield_parking_spaces.take_stalls(airfield_id);
            self.sync_airfield_hangar_doors(airfield_id);
            return false;
        };
        let mut spaces = self
            .airfield_parking_spaces
            .take_stalls(airfield_id)
            .unwrap_or_default();
        let resized = spaces.len() != capacity;
        spaces.resize(capacity, ParkingSlot::default());

        let mut assigned = std::collections::HashSet::new();
        for space in &mut spaces {
            let Some(jet_id) = space.object_id else {
                if resized {
                    space.reserved_for_exit = false;
                }
                continue;
            };
            let keeps_stall = self.objects.get(&jet_id).is_some_and(|jet| {
                jet.is_alive() && Self::is_aircraft(jet) && jet.producer_id == Some(airfield_id)
            }) && assigned.insert(jet_id);
            if !keeps_stall {
                *space = ParkingSlot::default();
            }
        }

        // Some callers arrive with a physically attached aircraft before they
        // claim a stall. Only a live containment link to this airfield can
        // claim the first available stall, in stable ObjectId order.
        let mut parked: Vec<_> = self
            .objects
            .registered()
            .filter_map(|(&jet_id, jet)| {
                (jet.is_alive()
                    && Self::is_aircraft(jet)
                    && jet.contained_by == Some(airfield_id)
                    && !assigned.contains(&jet_id)
                    && self.aircraft_parking_stall(jet_id).is_none())
                .then_some(jet_id)
            })
            .collect();
        parked.sort_unstable();
        for (space, jet_id) in spaces.iter_mut().filter(|slot| slot.is_available()).zip(parked) {
            space.assign_aircraft(jet_id);
            if let Some(jet) = self.objects.get_mut(&jet_id) {
                jet.producer_id = Some(airfield_id);
            }
        }

        self.airfield_parking_spaces.install_stalls(airfield_id, spaces);
        self.sync_airfield_hangar_doors(airfield_id);
        true
    }

    /// C++ ParkingPlaceBehavior::getSpaceIndex and FlightDeckBehavior::getSpaceIndex.
    pub(crate) fn aircraft_parking_stall(&self, jet_id: ObjectId) -> Option<usize> {
        let jet = self.objects.get(&jet_id)?;
        if let Some(producer) = jet.producer_id {
            if let Some(index) = self
                .airfield_parking_spaces
                .stall_index(producer, jet_id)
                .or_else(|| self.flight_deck_stall(producer, jet))
            {
                return Some(index);
            }
        }
        // SpawnBehavior can use another object's deck exit while keeping
        // the spawning object as the aircraft's producer.
        self.flight_decks
            .keys()
            .filter_map(|&carrier_id| {
                self.flight_deck_stall(carrier_id, jet)
                    .map(|index| (carrier_id, index))
            })
            .min_by_key(|&(carrier_id, _)| carrier_id)
            .map(|(_, index)| index)
    }

    fn flight_deck_stall(&self, carrier_id: ObjectId, jet: &Object) -> Option<usize> {
        let carrier = self.objects.get(&carrier_id)?;
        let deck = self.flight_decks.get(&carrier_id)?;
        if deck.owner_generation != carrier.visual_object_generation {
            return None;
        }
        deck.spaces.iter().position(|slot| {
            slot.object_id == Some(jet.id)
                && slot.object_generation == jet.visual_object_generation
        })
    }

    /// C++ `ParkingPlaceBehavior::hasReservedSpace` mirrored against the
    /// actual authored-space reservation, never a building garrison list.
    pub(super) fn airfield_has_reserved_space(&self, airfield_id: ObjectId, jet_id: ObjectId) -> bool {
        self.airfield_parking_spaces.stall_index(airfield_id, jet_id).is_some()
    }

    /// C++ `ParkingPlaceBehavior::reserveSpace`. The airfield owns the slot
    /// and the aircraft remembers its producer for future landings.
    pub(super) fn reserve_airfield_parking_space(
        &mut self,
        airfield_id: ObjectId,
        jet_id: ObjectId,
    ) -> Option<usize> {
        if !self.normalize_airfield_parking_spaces(airfield_id) {
            return None;
        }
        let existing = self.airfield_parking_spaces.stall_index(airfield_id, jet_id);
        let index = match existing {
            Some(index) => index,
            None => {
                let spaces = self.airfield_parking_spaces.stalls_mut(airfield_id)?;
                let index = spaces
                    .iter()
                    .position(ParkingSlot::is_available)?;
                spaces[index].assign_aircraft(jet_id);
                index
            }
        };
        let airfield_pos = self.objects.get(&airfield_id).map(|a| a.get_position());
        let jet_valid = self
            .objects
            .get(&jet_id)
            .is_some_and(|jet| Self::is_aircraft(jet) && jet.is_alive());
        if !jet_valid {
            // C++ reserveSpace never leaves the stall table mutated when the
            // reserving aircraft cannot take the reservation: undo the claim
            // before any early return so the slot stays available.
            if existing.is_none() {
                if let Some(spaces) = self.airfield_parking_spaces.stalls_mut(airfield_id) {
                    if let Some(space) = spaces.get_mut(index) {
                        space.object_id = None;
                    }
                }
                self.sync_airfield_hangar_doors(airfield_id);
            }
            return None;
        }
        let Some(jet) = self.objects.get_mut(&jet_id) else {
            return None;
        };
        jet.producer_id = Some(airfield_id);
        jet.capture_jet_producer_location(airfield_pos);
        self.sync_airfield_hangar_doors(airfield_id);
        Some(index)
    }

    /// Authored `NumRows × NumCols` stall count (C++ ParkingPlaceInfo length).
    fn authored_parking_capacity(metadata: &crate::game_logic::ParkingPlaceMetadata) -> usize {
        let rows = usize::try_from(metadata.num_rows).unwrap_or(0);
        let cols = usize::try_from(metadata.num_cols).unwrap_or(0);
        rows.saturating_mul(cols)
    }

    /// Free stalls that C++ `reserveSpace` / `DOOR_NONE_AVAILABLE` would accept.
    pub(in super::super::super) fn count_free_airfield_parking_slots(
        spaces: Option<&[ParkingSlot]>,
        capacity: usize,
    ) -> usize {
        match spaces {
            Some(spaces) if !spaces.is_empty() => spaces
                .iter()
                .filter(|space| space.is_available())
                .count(),
            _ => capacity,
        }
    }

    /// C++ `ParkingPlaceBehavior::shouldReserveDoorWhenQueued`.
    pub(crate) fn should_reserve_airfield_door_when_queued(
        &self,
        airfield_id: ObjectId,
        template: &crate::game_logic::ThingTemplate,
    ) -> bool {
        self.objects
            .get(&airfield_id)
            .is_some_and(Self::has_usable_airfield_parking_behavior)
            && template.is_kind_of(KindOf::Aircraft)
            && !Self::template_is_produced_at_helipad(template)
    }

    /// C++ `ParkingPlaceBehavior::reserveDoorForExit` — stall reserved, no occupant.
    pub(crate) fn reserve_airfield_door_for_exit(
        &mut self,
        airfield_id: ObjectId,
    ) -> Option<usize> {
        if !self.normalize_airfield_parking_spaces(airfield_id) {
            return None;
        }
        let spaces = self.airfield_parking_spaces.stalls_mut(airfield_id)?;
        let index = spaces
            .iter()
            .position(ParkingSlot::is_available)?;
        spaces[index].reserved_for_exit = true;
        self.sync_airfield_hangar_doors(airfield_id);
        Some(index)
    }

    /// C++ `ParkingPlaceBehavior::unreserveDoorForExit`.
    pub(crate) fn unreserve_airfield_door_for_exit(&mut self, airfield_id: ObjectId, door: usize) {
        if let Some(spaces) = self.airfield_parking_spaces.stalls_mut(airfield_id) {
            if let Some(space) = spaces.get_mut(door) {
                if space.object_id.is_none() {
                    space.reserved_for_exit = false;
                }
            }
        }
        self.sync_airfield_hangar_doors(airfield_id);
    }

    fn unreserve_nth_airfield_exit_door(&mut self, airfield_id: ObjectId, n: usize) {
        let door = self
            .airfield_parking_spaces
            .stalls(airfield_id)
            .and_then(|spaces| {
                spaces
                    .iter()
                    .enumerate()
                    .filter(|(_, space)| space.is_exit_reserved())
                    .nth(n)
                    .map(|(index, _)| index)
            });
        if let Some(door) = door {
            self.unreserve_airfield_door_for_exit(airfield_id, door);
        }
    }

    pub(crate) fn unreserve_all_airfield_exit_doors(&mut self, airfield_id: ObjectId) {
        if let Some(spaces) = self.airfield_parking_spaces.stalls_mut(airfield_id) {
            for space in spaces.iter_mut() {
                if space.object_id.is_none() {
                    space.reserved_for_exit = false;
                }
            }
        }
        self.sync_airfield_hangar_doors(airfield_id);
    }

    /// Queue-order index of a reserving production item (non-helipad aircraft).
    pub(crate) fn airfield_reserving_queue_index(
        &self,
        airfield_id: ObjectId,
        queue_pos: usize,
    ) -> Option<usize> {
        let building = self.objects.get(&airfield_id)?.building_data.as_ref()?;
        let mut n = 0usize;
        for (i, item) in building.production_queue.iter().enumerate() {
            if item.is_upgrade() {
                continue;
            }
            let Some(template) = self.templates.get(&item.template_name) else {
                continue;
            };
            if !self.should_reserve_airfield_door_when_queued(airfield_id, template) {
                continue;
            }
            if i == queue_pos {
                return Some(n);
            }
            n = n.saturating_add(1);
        }
        None
    }

    pub(crate) fn unreserve_airfield_door_for_cancelled_queue_item(
        &mut self,
        airfield_id: ObjectId,
        queue_pos: usize,
        template_name: &str,
    ) {
        let Some(template) = self.templates.get(template_name).cloned() else {
            return;
        };
        if !self.should_reserve_airfield_door_when_queued(airfield_id, &template) {
            return;
        }
        let Some(n) = self.airfield_reserving_queue_index(airfield_id, queue_pos) else {
            return;
        };
        self.unreserve_nth_airfield_exit_door(airfield_id, n);
    }

    /// C++ `exitObjectViaDoor` — claim a reserved-for-exit stall.
    fn claim_reserved_exit_parking_space(
        &mut self,
        airfield_id: ObjectId,
        jet_id: ObjectId,
    ) -> Option<usize> {
        if !self.normalize_airfield_parking_spaces(airfield_id) {
            return None;
        }
        let existing = self.airfield_parking_spaces.stall_index(airfield_id, jet_id);
        let index = match existing {
            Some(index) => index,
            None => {
                let spaces = self.airfield_parking_spaces.stalls_mut(airfield_id)?;
                let index = spaces
                    .iter()
                    .position(ParkingSlot::is_exit_reserved)?;
                spaces[index].assign_aircraft(jet_id);
                index
            }
        };
        let airfield_pos = self.objects.get(&airfield_id).map(|a| a.get_position());
        let jet = self.objects.get_mut(&jet_id)?;
        if !Self::is_aircraft(jet) || !jet.is_alive() {
            return None;
        }
        jet.producer_id = Some(airfield_id);
        jet.capture_jet_producer_location(airfield_pos);
        self.sync_airfield_hangar_doors(airfield_id);
        Some(index)
    }

    /// C++ `JetAIUpdateModuleData::m_keepsParkingSpaceWhenAirborne` default true.
    pub(super) fn object_keeps_parking_space_when_airborne(_object: &Object) -> bool {
        true
    }

    /// C++ `ParkingPlaceBehavior::exitObjectViaDoor` hangar/parking bone pose.
    pub(in super::super::super) fn place_produced_jet_at_parking_pose(
        &mut self,
        producer_id: ObjectId,
        jet_id: ObjectId,
    ) -> bool {
        self.place_produced_jet_at_parking_pose_with_effects(
            producer_id,
            jet_id,
            &mut Default::default(),
        )
    }
    pub(in super::super::super) fn place_produced_jet_at_parking_pose_with_effects(
        &mut self,
        producer_id: ObjectId,
        jet_id: ObjectId,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> bool {
        let pose_frame = self.frame;
        let Some(info) = self.calc_airfield_pp_info(producer_id, jet_id, effects.pristine_bones)
        else {
            return false;
        };
        let taxi_surfaces = self.locomotor_surfaces_at(info.hangar_internal);
        let Some(producer_birth) = self
            .objects
            .get(&producer_id)
            .map(|producer| std::sync::Arc::downgrade(&producer.visual_draw_identity_token))
        else {
            return false;
        };
        // C++ exitObjectViaDoor: position callbacks precede orientation and AI.
        if !self.set_owned_object_position_with_effects(
            jet_id,
            info.hangar_internal,
            pose_frame,
            effects,
        ) || !self.airfield_producer_is_current(producer_id, &producer_birth)
        {
            return false;
        }
        // C++ exitObjectViaDoor: for ParkInHangars=No the produced jet spawns
        // at hangarInternal and taxies to its distinct parkingSpace through
        // aiFollowExitProductionPath; only ParkInHangars=Yes (parkingSpace ==
        // hangarInternal) docks immediately.
        let taxis_to_parking = horiz_dist_sq(info.hangar_internal, info.parking_space) > 1.0;
        {
            let Some(jet) = self.objects.get_mut(&jet_id) else {
                return false;
            };
            jet.set_orientation_with_partition_owner(
                info.hangar_internal_orient,
                &mut self.partition_manager,
            );
            if taxis_to_parking {
                jet.status.airborne_target = false;
                jet.apply_taxiing_locomotor_set_for_surfaces_in(
                    taxi_surfaces,
                    self.locomotor_definitions.receiving(),
                );
            } else {
                jet.set_parking_reference_with_partition_owner(
                    Some(producer_id),
                    &mut self.partition_manager,
                );
                jet.set_ai_state(
                    AIState::Docked,
                    self.frame,
                    &mut crate::game_logic::ObjectAudio::queue(&mut self.queued_audio_events),
                );
                jet.set_status_moving(false);
                jet.status.airborne_target = false;
                jet.apply_taxiing_locomotor_set_for_surfaces_in(
                    taxi_surfaces,
                    self.locomotor_definitions.receiving(),
                );
                jet.movement.clear_path();
            }
        }
        if taxis_to_parking {
            // C++ exitObjectViaDoor aiFollowExitProductionPath(exitPath =
            // [parkingSpace], producer is ignoreObstacle). The jet docks at
            // its stall on arrival (maybe_dock_produced_taxi_jet).
            self.follow_exit_production_path(jet_id, &[info.parking_space], Some(producer_id));
        }
        {}
        self.admit_object_drawable_deselection(jet_id);
        self.sync_airfield_hangar_doors(producer_id);
        true
    }

    /// C++ `ParkingPlaceBehavior::exitObjectViaDoor` for a completed factory
    /// aircraft: its producer link is only a landing authority when the
    /// output was assigned one real authored parking space under the exact
    /// same controller.  The new jet remains outside generic containment and
    /// follows the ordinary production exit path while retaining the slot.
    pub(in super::super::super) fn reserve_produced_aircraft_parking_space(
        &mut self,
        producer_id: ObjectId,
        jet_id: ObjectId,
    ) -> bool {
        if !self
            .objects
            .get(&producer_id)
            .is_some_and(Self::has_usable_airfield_parking_behavior)
        {
            return false;
        }
        let produced_at_helipad = self
            .objects
            .get(&jet_id)
            .is_some_and(Self::object_is_produced_at_helipad);
        if produced_at_helipad {
            if let Some(jet) = self.objects.get_mut(&jet_id) {
                jet.producer_id = Some(producer_id);
            }
            self.objects
                .replace_airfield_pending_helipad_exit(jet_id, Some(producer_id));
            return true;
        }
        self.airfield_has_exact_controller_for_jet(jet_id, producer_id)
            && self
                .claim_reserved_exit_parking_space(producer_id, jet_id)
                .or_else(|| self.reserve_airfield_parking_space(producer_id, jet_id))
                .is_some()
    }

    /// C++ `ParkingPlaceBehavior::releaseSpace` for every reservation held by
    /// this aircraft.  Producer identity intentionally survives the release,
    /// matching JetAI's producer-first future landing preference.
    pub(super) fn release_airfield_parking_space_for_jet(&mut self, jet_id: ObjectId) -> Option<ObjectId> {
        let released_from = self.airfield_parking_spaces.release_aircraft(jet_id);
        if let Some(airfield_id) = released_from {
            self.sync_airfield_hangar_doors(airfield_id);
        }
        released_from
    }

    /// Count currently parked jets from the actual ParkingPlace reservation
    /// records.  En-route reservations remain occupied but are intentionally
    /// excluded from this parked-only view.
    pub(crate) fn airfield_parked_count(&self, airfield_id: ObjectId) -> usize {
        self.airfield_parking_spaces
            .stalls(airfield_id)
            .map(|spaces| {
                spaces
                    .iter()
                    .filter_map(|space| space.object_id)
                    .filter(|jet_id| {
                        self.objects.get(jet_id).is_some_and(|jet| {
                            jet.is_alive()
                                && Self::is_aircraft(jet)
                                && jet.contained_by == Some(airfield_id)
                        })
                    })
                    .count()
            })
            .unwrap_or(0)
    }
}
