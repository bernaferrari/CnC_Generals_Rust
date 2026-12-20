use super::*;

impl FlightDeckBehavior {
    fn reset_pp_info(&self, info: &mut SharedPPInfo) {
        *info = SharedPPInfo::default();
    }
}

impl FlightDeckBehavior {
    fn release_space_in_state(state: &mut FlightDeckState, id: ObjectID) {
        if let Some(space) = state
            .parking_spaces
            .iter_mut()
            .find(|space| space.object_id == id)
        {
            space.object_id = INVALID_OBJECT_ID;
        }
    }

    fn reserve_space_index(state: &mut FlightDeckState, id: ObjectID) -> Option<usize> {
        let index = state
            .parking_spaces
            .iter()
            .position(|space| space.object_id == id)
            .or_else(|| {
                state
                    .parking_spaces
                    .iter()
                    .position(|space| space.object_id == INVALID_OBJECT_ID)
            })?;
        state.parking_spaces[index].object_id = id;
        Some(index)
    }

    fn runway_reservation_in_state(
        state: &FlightDeckState,
        runway_index: Int,
        reservation_type: SharedRunwayReservationType,
    ) -> ObjectID {
        if let Some(runway) = state.runways.get(runway_index as usize) {
            match reservation_type {
                SharedRunwayReservationType::Takeoff => runway.in_use_by_for_takeoff,
                SharedRunwayReservationType::Landing => runway.in_use_by_for_landing,
            }
        } else {
            INVALID_OBJECT_ID
        }
    }
    pub(crate) fn get_runway_reservation_with_owner(
        &mut self,
        owner: &GameObject,
        runway: Int,
        reservation: SharedRunwayReservationType,
        now: UnsignedInt,
        dead: impl FnMut(ObjectID) -> bool,
    ) -> Result<ObjectID, String> {
        self.prepare_reservation_owner(owner)?;
        Self::purge_dead_with_lookup(&mut self.state, now, dead);
        Ok(Self::runway_reservation_in_state(
            &self.state,
            runway,
            reservation,
        ))
    }

    fn reserve_runway_in_state(
        state: &mut FlightDeckState,
        num_cols: Int,
        object_id: ObjectID,
        for_landing: Bool,
    ) -> Bool {
        let mut runway_index: Option<usize> = None;

        if !for_landing {
            let num_cols = num_cols.max(0) as usize;
            let row_limit = num_cols.min(state.parking_spaces.len());
            for space in state.parking_spaces.iter().take(row_limit) {
                if space.object_id == object_id {
                    runway_index = Some(space.runway_index);
                    break;
                }
            }
        } else {
            for space in state.parking_spaces.iter() {
                if space.object_id == object_id {
                    runway_index = Some(space.runway_index);
                    break;
                }
            }
        }

        let Some(runway_index) = runway_index else {
            return false;
        };

        let Some(runway) = state.runways.get_mut(runway_index) else {
            return false;
        };

        if for_landing {
            if runway.in_use_by_for_landing == object_id {
                return true;
            }
            if runway.in_use_by_for_landing == INVALID_OBJECT_ID {
                runway.in_use_by_for_landing = object_id;
                return true;
            }
            return false;
        }

        if runway.in_use_by_for_takeoff == object_id {
            return true;
        }
        if runway.in_use_by_for_takeoff == INVALID_OBJECT_ID {
            runway.in_use_by_for_takeoff = object_id;
            return true;
        }
        false
    }
}

impl FlightDeckBehavior {
    fn prepare_reservation_owner(&mut self, owner: &GameObject) -> Result<(), String> {
        if owner.get_id() != self.object_id {
            return Err("flight deck belongs to another owner".into());
        }
        if self.state.got_info {
            return Ok(());
        }
        if owner.test_status(crate::common::ObjectStatusTypes::UnderConstruction)
            || owner.test_status(crate::common::ObjectStatusTypes::Sold)
        {
            return Err("flight deck owner is unavailable".into());
        }
        if !self.config.read().thing_template_name.is_empty() {
            return Err("flight deck creation requires a supplied factory".into());
        }
        self.build_geometry_for_owner(owner, |_, _| INVALID_OBJECT_ID)
            .map_err(|error| error.to_string())
    }
    pub(crate) fn reserve_space_with_owner(
        &mut self,
        owner: &GameObject,
        rider: &mut GameObject,
        parking_offset: Real,
        info: &mut SharedPPInfo,
        now: UnsignedInt,
        dead: impl FnMut(ObjectID) -> bool,
    ) -> Result<Bool, String> {
        self.prepare_reservation_owner(owner)?;
        let id = rider.get_id();
        if id == INVALID_OBJECT_ID {
            return Ok(false);
        }
        Self::purge_dead_with_lookup(&mut self.state, now, dead);
        let Some(_) = Self::reserve_space_index(&mut self.state, id) else {
            return Ok(false);
        };
        if self.config.read().landing_deck_height_offset != 0.0 {
            rider.set_status(ObjectStatusMaskType::DECK_HEIGHT_OFFSET, true);
        }
        self.calc_pp_info(id, info);
        if parking_offset != 0.0 {
            info.parking_space.x += parking_offset * info.parking_orientation.cos();
            info.parking_space.y += parking_offset * info.parking_orientation.sin();
        }
        Ok(true)
    }
    pub(crate) fn release_space_with_owner(
        &mut self,
        owner: &GameObject,
        rider: &mut GameObject,
        now: UnsignedInt,
        dead: impl FnMut(ObjectID) -> bool,
    ) -> Result<(), String> {
        self.prepare_reservation_owner(owner)?;
        Self::purge_dead_with_lookup(&mut self.state, now, dead);
        Self::release_space_in_state(&mut self.state, rider.get_id());
        rider.clear_status(ObjectStatusMaskType::DECK_HEIGHT_OFFSET);
        Ok(())
    }

    pub(crate) fn reserve_runway_with_owner(
        &mut self,
        owner: &GameObject,
        id: ObjectID,
        landing: Bool,
        now: UnsignedInt,
        dead: impl FnMut(ObjectID) -> bool,
    ) -> Result<Bool, String> {
        self.prepare_reservation_owner(owner)?;
        if id == INVALID_OBJECT_ID {
            return Ok(false);
        }
        Self::purge_dead_with_lookup(&mut self.state, now, dead);
        Ok(Self::reserve_runway_in_state(
            &mut self.state,
            self.config.read().num_cols,
            id,
            landing,
        ))
    }
}

impl SharedParkingPlaceBehaviorInterface for FlightDeckBehavior {
    fn should_reserve_door_when_queued(&self, _thing_template: &ObjectTemplate) -> Bool {
        true
    }

    fn has_available_space_for(&self, _thing_template: &ObjectTemplate) -> Bool {
        let state = &self.state;
        if !state.got_info {
            return false;
        }
        for space in &state.parking_spaces {
            let mut id = space.object_id;
            if id != INVALID_OBJECT_ID {
                let dead = TheGameLogic::find_object_by_id(id)
                    .and_then(|arc| arc.read().ok().map(|guard| guard.is_effectively_dead()))
                    .unwrap_or(true);
                if dead {
                    id = INVALID_OBJECT_ID;
                }
            }
            if id == INVALID_OBJECT_ID {
                return true;
            }
        }
        false
    }

    fn has_reserved_space(&self, object_id: ObjectID) -> Bool {
        if object_id == INVALID_OBJECT_ID {
            return false;
        }
        let state = &self.state;
        if !state.got_info {
            return false;
        }
        state
            .parking_spaces
            .iter()
            .any(|space| space.object_id == object_id)
    }

    fn get_space_index(&self, object_id: ObjectID) -> Int {
        if object_id == INVALID_OBJECT_ID {
            return -1;
        }
        let state = &self.state;
        state
            .parking_spaces
            .iter()
            .position(|space| space.object_id == object_id)
            .map(|i| i as Int)
            .unwrap_or(-1)
    }

    fn reserve_space(
        &mut self,
        object_id: ObjectID,
        parking_offset: Real,
        info: &mut SharedPPInfo,
    ) -> Bool {
        if object_id == INVALID_OBJECT_ID {
            return false;
        }

        let got_info = self.state.got_info;
        if !got_info {
            let _ = self.build_info(true);
        }

        let state = &mut self.state;
        Self::purge_dead(state);

        let Some(_) = Self::reserve_space_index(state, object_id) else {
            return false;
        };
        if self.config.read().landing_deck_height_offset != 0.0 {
            if let Some(obj) = TheGameLogic::find_object_by_id(object_id) {
                if let Ok(mut guard) = obj.write() {
                    guard.set_status(ObjectStatusMaskType::DECK_HEIGHT_OFFSET, true);
                }
            }
        }

        self.calc_pp_info(object_id, info);
        if parking_offset != 0.0 {
            info.parking_space.x += parking_offset * info.parking_orientation.cos();
            info.parking_space.y += parking_offset * info.parking_orientation.sin();
        }

        true
    }

    fn release_space(&mut self, object_id: ObjectID) {
        let got_info = self.state.got_info;
        if !got_info {
            let _ = self.build_info(true);
        }
        let state = &mut self.state;
        Self::purge_dead(state);
        Self::release_space_in_state(state, object_id);

        if let Some(obj) = TheGameLogic::find_object_by_id(object_id) {
            if let Ok(mut guard) = obj.write() {
                guard.clear_status(ObjectStatusMaskType::DECK_HEIGHT_OFFSET);
            }
        }
    }

    fn reserve_runway(&mut self, object_id: ObjectID, for_landing: Bool) -> Bool {
        if object_id == INVALID_OBJECT_ID {
            return false;
        }
        let got_info = self.state.got_info;
        if !got_info {
            let _ = self.build_info(true);
        }
        let state = &mut self.state;
        Self::purge_dead(state);
        Self::reserve_runway_in_state(state, self.config.read().num_cols, object_id, for_landing)
    }

    fn calc_pp_info(&self, object_id: ObjectID, info: &mut SharedPPInfo) {
        let config = self.config.read();
        let state = &self.state;
        if !state.got_info {
            return;
        }
        if let Some((_, space)) = state
            .parking_spaces
            .iter()
            .enumerate()
            .find(|(_, s)| s.object_id == object_id)
        {
            self.reset_pp_info(info);
            let runway_index = space.runway_index;
            if let Some(runway) = state.runways.get(runway_index) {
                let approach_dist = 0.75;
                info.parking_space = space.position;
                info.runway_prep = space.position;
                info.parking_orientation = space.orientation;
                info.runway_start = runway.start;
                info.runway_end = runway.end;
                info.runway_exit = runway.end;
                info.runway_exit.x += (runway.end.x - runway.start.x) * approach_dist;
                info.runway_exit.y += (runway.end.y - runway.start.y) * approach_dist;
                info.runway_exit.z =
                    runway.end.z + config.approach_height + config.landing_deck_height_offset;

                info.runway_landing_start = runway.landing_start;
                info.runway_landing_end = runway.landing_end;
                info.runway_approach = runway.landing_start;
                info.runway_approach.x +=
                    (runway.landing_start.x - runway.landing_end.x) * approach_dist;
                info.runway_approach.y +=
                    (runway.landing_start.y - runway.landing_end.y) * approach_dist;
                info.runway_approach.z = runway.landing_start.z
                    + config.approach_height
                    + config.landing_deck_height_offset;

                let vector = info.runway_start - info.runway_end;
                info.runway_takeoff_dist = vector.length();

                if runway.in_use_by_for_takeoff == object_id {
                    info.runway_start = info.runway_prep;
                }
            }
        }
    }

    fn release_runway(&mut self, object_id: ObjectID) {
        let got_info = self.state.got_info;
        if !got_info {
            let _ = self.build_info(true);
        }
        let state = &mut self.state;
        Self::purge_dead(state);

        for runway in state.runways.iter_mut() {
            if runway.in_use_by_for_takeoff == object_id {
                runway.in_use_by_for_takeoff = INVALID_OBJECT_ID;
            }
            if runway.in_use_by_for_landing == object_id {
                runway.in_use_by_for_landing = INVALID_OBJECT_ID;
            }
        }
    }

    fn get_runway_count(&self) -> Int {
        self.config.read().num_cols.max(0)
    }

    fn get_runway_reservation(
        &mut self,
        runway_index: Int,
        reservation_type: SharedRunwayReservationType,
    ) -> ObjectID {
        let got_info = self.state.got_info;
        if !got_info {
            return INVALID_OBJECT_ID;
        }
        let state = &mut self.state;
        Self::purge_dead(state);
        Self::runway_reservation_in_state(state, runway_index, reservation_type)
    }

    fn transfer_runway_reservation_to_next_in_line_for_takeoff(&mut self, object_id: ObjectID) {
        let _ = object_id;
    }

    fn get_approach_height(&self) -> Real {
        self.config.read().approach_height
    }

    fn get_landing_deck_height_offset(&self) -> Real {
        self.config.read().landing_deck_height_offset
    }

    fn set_healee(&mut self, healee: Option<ObjectID>, add: Bool) {
        let object_id = healee.unwrap_or(OBJECT_INVALID_ID);
        FlightDeckBehavior::set_healee(self, object_id, add);
    }

    fn kill_all_parked_units(&mut self) {
        let _ = FlightDeckBehavior::kill_all_parked_units(self);
    }

    fn calc_best_parking_assignment(
        &mut self,
        object_id: ObjectID,
        pos: &mut Coord3D,
        mut old_index: Option<&mut Int>,
        mut new_index: Option<&mut Int>,
    ) -> Bool {
        match FlightDeckBehavior::calc_best_parking_assignment(self, object_id) {
            Ok((position, old, new)) => {
                *pos = position;
                if let (Some(old_index), Some(old)) = (old_index.as_deref_mut(), old) {
                    *old_index = old;
                }
                if let (Some(new_index), Some(new)) = (new_index.as_deref_mut(), new) {
                    *new_index = new;
                }
                true
            }
            Err(_) => false,
        }
    }

    fn get_taxi_locations(&self, id: ObjectID) -> Option<&Vec<Coord3D>> {
        let state = &self.state;
        let runway_index = state
            .parking_spaces
            .iter()
            .find(|space| space.object_id == id)
            .map(|space| space.runway_index)?;
        self.taxi_locations_cache.get(runway_index)
    }

    fn get_creation_locations(&self, id: ObjectID) -> Option<&Vec<Coord3D>> {
        let state = &self.state;
        let runway_index = state
            .parking_spaces
            .iter()
            .find(|space| space.object_id == id)
            .map(|space| space.runway_index)?;
        self.creation_locations_cache.get(runway_index)
    }
}
