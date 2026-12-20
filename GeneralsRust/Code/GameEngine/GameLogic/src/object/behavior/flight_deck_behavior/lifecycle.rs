use super::*;

impl FlightDeckBehavior {
    /// Create a new flight deck behavior
    pub fn new(object_id: ObjectID, config: FlightDeckBehaviorModuleData) -> Self {
        Self::new_with_module_data(
            object_id,
            game_engine::common::thing::module::ModuleDataHandle::new(config),
        )
    }

    pub fn new_with_module_data(
        object_id: ObjectID,
        handle: game_engine::common::thing::module::ModuleDataHandle,
    ) -> Self {
        let view = game_engine::common::thing::module::ModuleDataView::new(handle, |data| {
            data.downcast_ref::<FlightDeckBehaviorModuleData>()
                .expect("Invalid FlightDeckBehavior data")
        });
        let config = view.read();
        let num_spaces = (config.num_rows * config.num_cols) as usize;
        let mut parking_spaces = Vec::with_capacity(num_spaces);

        // Initialize parking spaces
        // Note: In C++ (FlightDeckBehavior.cpp:163-212), positions are calculated from bone names
        // using getSingleLogicalBonePosition(). In Rust, we initialize with zero and expect
        // the game engine to provide bone position lookups during runtime.
        let num_rows = config.num_rows.max(0) as usize;
        let num_cols = config.num_cols.max(0) as usize;
        for _row in 0..num_rows {
            for col in 0..num_cols {
                parking_spaces.push(ParkingSpace {
                    object_id: INVALID_OBJECT_ID,
                    position: Coord3D::new(0.0, 0.0, 0.0), // Will be set from bone positions at runtime
                    orientation: 0.0,
                    runway_index: col,
                });
            }
        }

        // Initialize runways
        let mut runways = Vec::with_capacity(config.num_cols as usize);
        for _ in 0..config.num_cols {
            runways.push(Runway::default());
        }

        let state = FlightDeckState {
            parking_spaces,
            runways,
            healing_objects: VecDeque::new(),
            next_heal_frame: NEVER,
            next_cleanup_frame: 0,
            started_production_frame: NEVER,
            next_allowed_production_frame: 0,
            next_launch_wave_frame: [0; MAX_RUNWAYS],
            ramp_up_frame: [0; MAX_RUNWAYS],
            catapult_system_frame: [0; MAX_RUNWAYS],
            lower_ramp_frame: [0; MAX_RUNWAYS],
            ramp_up: [false; MAX_RUNWAYS],
            got_info: false,
        };
        drop(config);
        let now = crate::helpers::TheGameLogic::get_frame();
        Self {
            config: view,
            thing_template: None,
            state,
            taxi_locations_cache: vec![Vec::new(); num_cols],
            creation_locations_cache: vec![Vec::new(); num_cols],
            designated_target: INVALID_OBJECT_ID,
            designated_position: Coord3D::origin(),
            designated_command: AiCommandType::NoCommand,
            object_id,
            initial_wake_frame: now.saturating_add(1),
        }
    }

    pub fn from_module_thing(
        thing: Arc<dyn ModuleThing>,
        module_data: game_engine::common::thing::module::ModuleDataHandle,
    ) -> Result<Self, Box<dyn std::error::Error + Send + Sync>> {
        if !module_data.is::<FlightDeckBehaviorModuleData>() {
            return Err("Invalid module data type for FlightDeckBehavior".into());
        }
        let module_object = thing
            .as_object()
            .ok_or_else(|| "FlightDeckBehavior requires an owning object".to_string())?;
        Ok(Self::new_with_module_data(
            module_object.get_object_id(),
            module_data,
        ))
    }

    /// Update the flight deck behavior (called each frame)
    pub fn update(&mut self, current_frame: u32) -> BehaviorResult<UpdateSleepTime> {
        let got_info = self.state.got_info;
        if !got_info {
            self.build_info(true)?;
        }
        {
            let config = self.config.read();
            let state = &mut self.state;
            Self::purge_dead(state);

            // Update healing
            Self::update_healing(state, current_frame, self.object_id, config.heal_amount)?;

            // Update parking space assignments
            Self::update_parking_assignments(
                state,
                current_frame,
                self.object_id,
                self.designated_command,
                &config,
            );

            // Handle replacement production
            Self::update_replacements(state, current_frame, self.object_id, &config);
        }

        let mut state_for_launch = { self.state.clone() };
        self.update_launch_waves(&mut state_for_launch, current_frame);
        {
            self.state = state_for_launch;
        }

        if let Some(owner_arc) = TheGameLogic::find_object_by_id(self.object_id) {
            if let Ok(mut owner_guard) = owner_arc.write() {
                let has_aircraft = self
                    .state
                    .parking_spaces
                    .iter()
                    .any(|space| space.object_id != INVALID_OBJECT_ID);
                owner_guard.set_status(ObjectStatusMaskType::NO_ATTACK, !has_aircraft);
            }
        }

        Ok(UPDATE_SLEEP_NONE)
    }

    pub(super) fn purge_dead(state: &mut FlightDeckState) {
        Self::purge_dead_with_lookup(state, TheGameLogic::get_frame(), |id| {
            TheGameLogic::find_object_by_id(id)
                .and_then(|object| {
                    object
                        .read()
                        .ok()
                        .map(|object| object.is_effectively_dead())
                })
                .unwrap_or(true)
        });
    }

    pub(super) fn purge_dead_with_lookup(
        state: &mut FlightDeckState,
        now: UnsignedInt,
        mut dead: impl FnMut(ObjectID) -> bool,
    ) {
        for space in state.parking_spaces.iter_mut() {
            if space.object_id == INVALID_OBJECT_ID {
                continue;
            }
            let is_dead = dead(space.object_id);
            if is_dead {
                space.object_id = INVALID_OBJECT_ID;
            }
        }

        for runway in state.runways.iter_mut() {
            if runway.in_use_by_for_takeoff != INVALID_OBJECT_ID {
                let dead = dead(runway.in_use_by_for_takeoff);
                if dead {
                    runway.in_use_by_for_takeoff = INVALID_OBJECT_ID;
                }
            }
            if runway.in_use_by_for_landing != INVALID_OBJECT_ID {
                let dead = dead(runway.in_use_by_for_landing);
                if dead {
                    runway.in_use_by_for_landing = INVALID_OBJECT_ID;
                }
            }
        }

        let mut purged = false;
        state.healing_objects.retain(|info| {
            if info.object_id == INVALID_OBJECT_ID {
                purged = true;
                return false;
            }
            let dead = dead(info.object_id);
            if dead {
                purged = true;
            }
            !dead
        });
        if purged {
            Self::reset_wake_frame_at(state, now);
        }
    }

    pub(super) fn build_info(&mut self, create_units: Bool) -> BehaviorResult<()> {
        if self.state.got_info {
            return Ok(());
        }

        let Some(owner_arc) = TheGameLogic::find_object_by_id(self.object_id) else {
            return Err(BehaviorError::ObjectNotFound { id: self.object_id });
        };
        let Ok(owner_guard) = owner_arc.read() else {
            return Err(BehaviorError::ObjectNotFound { id: self.object_id });
        };
        if owner_guard.test_status(crate::common::ObjectStatusTypes::UnderConstruction)
            || owner_guard.test_status(crate::common::ObjectStatusTypes::Sold)
        {
            return Ok(());
        }

        self.thing_template =
            TheThingFactory::find_template(self.config.read().thing_template_name.as_str());

        let template = self.thing_template.clone();
        let deck_height_offset = self.config.read().landing_deck_height_offset;
        self.build_geometry_for_owner(&owner_guard, |prep, orient| {
            let mut object_id = INVALID_OBJECT_ID;
            if let (Some(template), true) = (&template, create_units) {
                if let Some(team_arc) = owner_guard
                    .with_controlling_player(|player_guard| player_guard.get_default_team())
                    .flatten()
                {
                    if let Ok(team_guard) = team_arc.read() {
                        if let Ok(factory) = TheThingFactory::get() {
                            if let Ok(jet_arc) =
                                factory.new_object(Arc::clone(template), &*team_guard)
                            {
                                if let Ok(mut jet_guard) = jet_arc.write() {
                                    jet_guard.set_producer(Some(&owner_guard));
                                    if deck_height_offset != 0.0 {
                                        jet_guard.set_status(
                                            ObjectStatusMaskType::DECK_HEIGHT_OFFSET,
                                            true,
                                        );
                                    }
                                    let _ = jet_guard.set_position(&prep);
                                    let _ = jet_guard.set_orientation(orient);
                                    object_id = jet_guard.get_id();
                                }
                            }
                        }
                    }
                }
            }
            object_id
        })
    }

    pub(super) fn build_geometry_for_owner(
        &mut self,
        owner_guard: &GameObject,
        mut create_unit: impl FnMut(Coord3D, Real) -> ObjectID,
    ) -> BehaviorResult<()> {
        let config = self.config.read();
        let state = &mut self.state;
        let num_rows = config.num_rows.max(0) as usize;
        let num_cols = config.num_cols.max(0).min(MAX_RUNWAYS as i32) as usize;

        state.parking_spaces.clear();
        state.runways.clear();
        self.taxi_locations_cache = vec![Vec::new(); num_cols];
        self.creation_locations_cache = vec![Vec::new(); num_cols];

        for row in 0..num_rows {
            for col in 0..num_cols {
                let runway_info = &config.runway_info[col];
                let bone_name = runway_info.spaces_bone_names.get(row);
                let mut prep = Coord3D::origin();
                let mut orient = 0.0;
                if let Some(bone_name) = bone_name {
                    let (found, pos, transform) =
                        owner_guard.get_single_logical_bone_position(bone_name);
                    if found {
                        prep = pos;
                        let (_, rotation, _) = transform.to_scale_rotation_translation();
                        orient = rotation.to_euler(EulerRot::XYZ).2;
                    }
                }

                let object_id = create_unit(prep, orient);

                state.parking_spaces.push(ParkingSpace {
                    object_id,
                    position: prep,
                    orientation: orient,
                    runway_index: col,
                });
            }
        }

        for col in 0..num_cols {
            let runway_info = &config.runway_info[col];
            let mut runway = Runway::default();

            let (found_start, start, _) =
                owner_guard.get_single_logical_bone_position(&runway_info.takeoff_bone_names[0]);
            let (found_end, end, _) =
                owner_guard.get_single_logical_bone_position(&runway_info.takeoff_bone_names[1]);
            if found_start {
                runway.start = start;
            }
            if found_end {
                runway.end = end;
            }

            let (found_landing_start, landing_start, _) =
                owner_guard.get_single_logical_bone_position(&runway_info.landing_bone_names[0]);
            let (found_landing_end, landing_end, _) =
                owner_guard.get_single_logical_bone_position(&runway_info.landing_bone_names[1]);
            if found_landing_start {
                runway.landing_start = landing_start;
            }
            if found_landing_end {
                runway.landing_end = landing_end;
            }

            runway.taxi_locations.clear();
            for bone in &runway_info.taxi_bone_names {
                let (found, pos, _) = owner_guard.get_single_logical_bone_position(bone);
                if found {
                    runway.taxi_locations.push(pos);
                }
            }
            if col < self.taxi_locations_cache.len() {
                self.taxi_locations_cache[col] = runway.taxi_locations.clone();
            }

            runway.creation_locations.clear();
            let mut first_creation = true;
            for bone in &runway_info.creation_bone_names {
                let (found, pos, transform) = owner_guard.get_single_logical_bone_position(bone);
                if found {
                    runway.creation_locations.push(pos);
                    if first_creation {
                        first_creation = false;
                        runway.start_transform = transform;
                        let (_, rotation, _) = transform.to_scale_rotation_translation();
                        runway.start_orient = rotation.to_euler(EulerRot::XYZ).2;
                    }
                }
            }
            if col < self.creation_locations_cache.len() {
                self.creation_locations_cache[col] = runway.creation_locations.clone();
            }

            runway.in_use_by_for_takeoff = INVALID_OBJECT_ID;
            runway.in_use_by_for_landing = INVALID_OBJECT_ID;

            state.runways.push(runway);
        }

        state.got_info = true;
        Ok(())
    }

    /// Update healing for parked aircraft
    fn update_healing(
        state: &mut FlightDeckState,
        now: UnsignedInt,
        owner_id: ObjectID,
        heal_amount: Real,
    ) -> BehaviorResult<()> {
        const HEAL_RATE_FRAMES: UnsignedInt = LOGICFRAMES_PER_SECOND / 5;

        if now < state.next_heal_frame {
            return Ok(());
        }

        state.next_heal_frame = now + HEAL_RATE_FRAMES;
        let amount = HEAL_RATE_FRAMES as f32 * heal_amount * SECONDS_PER_LOGICFRAME_REAL;

        state.healing_objects.retain(|info| {
            if info.object_id == INVALID_OBJECT_ID {
                return false;
            }
            let Some(obj_arc) = TheGameLogic::find_object_by_id(info.object_id) else {
                return false;
            };
            let Ok(obj_guard) = obj_arc.read() else {
                return true;
            };
            if obj_guard.is_effectively_dead() {
                return false;
            }
            drop(obj_guard);
            let _ = Self::heal_object(owner_id, info.object_id, amount);
            true
        });
        Ok(())
    }

    fn reset_wake_frame(state: &mut FlightDeckState) {
        Self::reset_wake_frame_at(state, TheGameLogic::get_frame());
    }
    fn reset_wake_frame_at(state: &mut FlightDeckState, now: UnsignedInt) {
        const HEAL_RATE_FRAMES: UnsignedInt = LOGICFRAMES_PER_SECOND / 5;
        if state.healing_objects.is_empty() {
            state.next_heal_frame = NEVER;
        } else {
            state.next_heal_frame = now.wrapping_add(HEAL_RATE_FRAMES);
        }
    }

    /// Heal an object
    fn heal_object(owner_id: ObjectID, object_id: ObjectID, amount: f32) -> BehaviorResult<()> {
        let Some(object_arc) = TheGameLogic::find_object_by_id(object_id) else {
            return Err(BehaviorError::ObjectNotFound { id: object_id });
        };
        let Ok(mut object_guard) = object_arc.write() else {
            return Err(BehaviorError::ObjectNotFound { id: object_id });
        };

        if let Some(source_arc) = TheGameLogic::find_object_by_id(owner_id) {
            if let Ok(source_guard) = source_arc.read() {
                let _ = object_guard.attempt_healing(amount, Some(&*source_guard));
                return Ok(());
            }
        }
        let _ = object_guard.attempt_healing(amount, None);
        Ok(())
    }

    /// Kill all parked units
    pub fn kill_all_parked_units(&mut self) -> BehaviorResult<()> {
        let state = &mut self.state;
        for space in &state.parking_spaces {
            if space.object_id != INVALID_OBJECT_ID {
                let Some(obj_arc) = TheGameLogic::find_object_by_id(space.object_id) else {
                    continue;
                };
                let Ok(mut obj_guard) = obj_arc.write() else {
                    continue;
                };
                if obj_guard.is_effectively_dead() {
                    continue;
                }

                let takeoff_or_landing = obj_guard
                    .get_ai()
                    .and_then(|ai| {
                        ai.lock()
                            .ok()
                            .map(|ai| ai.is_takeoff_or_landing_in_progress())
                    })
                    .unwrap_or(false);

                if obj_guard.is_above_terrain() && !takeoff_or_landing {
                    continue;
                }

                obj_guard.kill(None, None);
            }
        }
        Self::purge_dead(state);
        Ok(())
    }

    /// Defect all parked units to a new team
    pub fn defect_all_parked_units(
        &mut self,
        new_team: Arc<RwLock<SharedTeam>>,
        detection_time: u32,
    ) -> BehaviorResult<()> {
        let parked_ids: Vec<ObjectID> = {
            let state = &self.state;
            state
                .parking_spaces
                .iter()
                .filter_map(|space| {
                    if space.object_id != INVALID_OBJECT_ID {
                        Some(space.object_id)
                    } else {
                        None
                    }
                })
                .collect()
        };

        for object_id in parked_ids {
            self.defect_object_to_team(object_id, Arc::clone(&new_team), detection_time)?;
        }
        Ok(())
    }

    /// Defect object to team
    fn defect_object_to_team(
        &mut self,
        object_id: ObjectID,
        team: Arc<RwLock<SharedTeam>>,
        detection_time: u32,
    ) -> BehaviorResult<()> {
        let Some(obj_arc) = TheGameLogic::find_object_by_id(object_id) else {
            return Ok(());
        };
        let Ok(mut obj_guard) = obj_arc.write() else {
            return Ok(());
        };
        if obj_guard.is_effectively_dead() {
            return Ok(());
        }

        let takeoff_or_landing = obj_guard
            .get_ai()
            .and_then(|ai| {
                ai.lock()
                    .ok()
                    .map(|ai| ai.is_takeoff_or_landing_in_progress())
            })
            .unwrap_or(false);

        if obj_guard.is_above_terrain() && !takeoff_or_landing {
            let new_team_player_id = team.read().ok().and_then(|t| t.get_controlling_player_id());
            let obj_player_id = obj_guard.get_controlling_player_id();
            if new_team_player_id != obj_player_id {
                if obj_guard.get_producer_id() == self.object_id {
                    obj_guard.set_producer(None);
                }
                drop(obj_guard);
                self.release_space(object_id);
            }
            return Ok(());
        }

        obj_guard.defect(Some(team), detection_time);
        Ok(())
    }

    /// Set healee object
    pub fn set_healee(&mut self, healee: ObjectID, add: bool) {
        let state = &mut self.state;
        if add {
            if state
                .healing_objects
                .iter()
                .any(|info| info.object_id == healee)
            {
                return;
            }
            state.healing_objects.push_back(HealingInfo {
                object_id: healee,
                heal_start_frame: TheGameLogic::get_frame(),
            });
            Self::reset_wake_frame(state);
        } else {
            let initial_len = state.healing_objects.len();
            state
                .healing_objects
                .retain(|info| info.object_id != healee);
            if state.healing_objects.len() != initial_len {
                Self::reset_wake_frame(state);
            }
        }
    }
}

/// Get statistics about the flight deck
impl FlightDeckBehavior {
    pub fn get_statistics(&self) -> FlightDeckStatistics {
        let state = &self.state;

        let occupied_spaces = state
            .parking_spaces
            .iter()
            .filter(|space| space.object_id != INVALID_OBJECT_ID)
            .count();

        FlightDeckStatistics {
            total_parking_spaces: state.parking_spaces.len(),
            occupied_spaces,
            available_spaces: state.parking_spaces.len() - occupied_spaces,
            runway_count: state.runways.len(),
            healing_count: state.healing_objects.len(),
        }
    }
}
