use super::*;

impl FlightDeckBehavior {
    pub(super) fn update_parking_assignments(
        state: &mut FlightDeckState,
        now: UnsignedInt,
        owner_id: ObjectID,
        designated_command: AiCommandType,
        config: &FlightDeckBehaviorModuleData,
    ) {
        if config.cleanup_frames == 0 {
            return;
        }

        if now < state.next_cleanup_frame {
            return;
        }

        state.next_cleanup_frame = now + config.cleanup_frames;

        let num_cols = config.num_cols.max(0) as usize;
        if num_cols == 0 {
            return;
        }

        let mut complete = vec![false; num_cols];

        for index in 0..state.parking_spaces.len() {
            let runway_index = state.parking_spaces[index].runway_index;
            let non_idle_id = state.parking_spaces[index].object_id;

            let non_idle_can_give_up = if non_idle_id == INVALID_OBJECT_ID {
                true
            } else if let Some(obj_arc) = TheGameLogic::find_object_by_id(non_idle_id) {
                if let Ok(obj_guard) = obj_arc.read() {
                    Self::is_able_to_give_up_parking_space(&obj_guard, state, designated_command)
                } else {
                    false
                }
            } else {
                true
            };

            if !non_idle_can_give_up {
                continue;
            }

            let mut moved = false;
            let mut temp_index = index + num_cols;
            while temp_index < state.parking_spaces.len() {
                if complete[runway_index] {
                    break;
                }

                let parked_id = state.parking_spaces[temp_index].object_id;
                if parked_id != INVALID_OBJECT_ID {
                    if let Some(parked_arc) = TheGameLogic::find_object_by_id(parked_id) {
                        if let Ok(mut parked_guard) = parked_arc.write() {
                            if Self::is_able_to_move_forward(&parked_guard) {
                                state.parking_spaces[index].object_id = parked_id;
                                state.parking_spaces[temp_index].object_id = non_idle_id;

                                parked_guard
                                    .set_status(ObjectStatusMaskType::REASSIGN_PARKING, true);

                                if let Some(ai) = parked_guard.get_ai() {
                                    let mut exit_path = Vec::with_capacity(1);
                                    exit_path.push(state.parking_spaces[index].position);
                                    ai.ai_follow_exit_production_path(
                                        &exit_path,
                                        Some(owner_id),
                                        crate::ai::CommandSourceType::FromAi,
                                    );
                                }

                                complete[runway_index] = true;
                                state.next_cleanup_frame = now + config.human_follow_frames;
                                moved = true;
                            }
                        }
                    }
                }

                if moved {
                    break;
                }

                temp_index += num_cols;
            }
        }
    }

    pub(super) fn update_replacements(
        state: &mut FlightDeckState,
        now: UnsignedInt,
        owner_id: ObjectID,
        config: &FlightDeckBehaviorModuleData,
    ) {
        if state.next_allowed_production_frame <= now {
            state.started_production_frame = NEVER;
        }

        if config.thing_template_name.is_empty() {
            return;
        }

        let Some(owner_arc) = TheGameLogic::find_object_by_id(owner_id) else {
            return;
        };
        let Ok(owner_guard) = owner_arc.write() else {
            return;
        };

        for space in &state.parking_spaces {
            if space.object_id != INVALID_OBJECT_ID {
                continue;
            }

            if now < state.next_allowed_production_frame {
                break;
            }

            let mut queued = false;
            let mut checked = false;
            for module_handle in owner_guard.behavior_modules() {
                let matched = module_handle.with_module(|module| {
                    let Some(prod) = module.get_production_control_interface() else {
                        return false;
                    };
                    if prod.queue_size() == 0 && !prod.is_producing() {
                        let player_id =
                            owner_guard.get_controlling_player_id().unwrap_or(0) as ObjectID;
                        if prod
                            .start_production(config.thing_template_name.clone(), player_id)
                            .is_ok()
                        {
                            queued = true;
                        }
                    }
                    true
                });
                if matched {
                    checked = true;
                    break;
                }
            }

            if !checked {
                for mut behavior in owner_guard.get_behavior_modules() {
                    let Ok(mut behavior_guard) = behavior.access() else {
                        continue;
                    };
                    if let Some(prod) = behavior_guard.get_production_update_interface() {
                        if prod.get_queue_size() == 0 && !prod.is_producing() {
                            let player_id =
                                owner_guard.get_controlling_player_id().unwrap_or(0) as ObjectID;
                            if prod
                                .start_production(config.thing_template_name.clone(), player_id)
                                .is_ok()
                            {
                                queued = true;
                            }
                        }
                    }

                    if queued {
                        break;
                    }
                }
            }

            if queued {
                state.started_production_frame = now;
                state.next_allowed_production_frame =
                    now + config.replacement_frames + config.dock_animation_frames;
            }

            break;
        }
    }

    fn has_takeoff_orders(&mut self) -> Bool {
        let target_alive = if self.designated_target == INVALID_OBJECT_ID {
            true
        } else {
            TheGameLogic::find_object_by_id(self.designated_target).is_some()
        };

        match self.designated_command {
            AiCommandType::GuardPosition
            | AiCommandType::AttackPosition
            | AiCommandType::AttackMoveToPosition => true,
            AiCommandType::ForceAttackObject | AiCommandType::AttackObject => {
                if target_alive {
                    true
                } else {
                    self.designated_command = AiCommandType::NoCommand;
                    self.designated_target = INVALID_OBJECT_ID;
                    false
                }
            }
            AiCommandType::Idle => false,
            _ => false,
        }
    }

    fn propagate_orders_to_planes(&self, state: &FlightDeckState) {
        for space in &state.parking_spaces {
            if space.object_id == INVALID_OBJECT_ID {
                continue;
            }
            let Some(jet_arc) = TheGameLogic::find_object_by_id(space.object_id) else {
                continue;
            };
            let Ok(jet_guard) = jet_arc.read() else {
                continue;
            };
            if Self::is_able_to_give_up_parking_space(&jet_guard, state, self.designated_command) {
                self.propagate_order_to_specific_plane(&jet_guard);
            }
        }
    }

    fn propagate_order_to_specific_plane(&self, jet: &GameObject) {
        let Some(ai) = jet.get_ai() else {
            return;
        };
        let target_arc = if self.designated_target != INVALID_OBJECT_ID {
            TheGameLogic::find_object_by_id(self.designated_target)
        } else {
            None
        };

        match self.designated_command {
            AiCommandType::GuardPosition => {
                ai.ai_guard_position(
                    &self.designated_position,
                    GuardMode::Normal,
                    CommandSourceType::FromAi,
                );
            }
            AiCommandType::AttackPosition => {
                ai.ai_attack_position(
                    &self.designated_position,
                    NO_MAX_SHOTS_LIMIT,
                    CommandSourceType::FromAi,
                );
            }
            AiCommandType::ForceAttackObject | AiCommandType::AttackObject => {
                if let Some(target_arc) = target_arc {
                    ai.ai_force_attack_object(
                        target_arc.read().ok().map(|g| g.get_id()).unwrap_or(0),
                        NO_MAX_SHOTS_LIMIT,
                        CommandSourceType::FromPlayer,
                    );
                }
            }
            AiCommandType::AttackMoveToPosition => {
                ai.ai_attack_move_to_position(
                    &self.designated_position,
                    NO_MAX_SHOTS_LIMIT,
                    CommandSourceType::FromAi,
                );
            }
            AiCommandType::Idle => {
                ai.ai_enter(self.object_id, CommandSourceType::FromAi);
            }
            _ => {}
        }
    }

    fn door_flags_for_runway(
        &self,
        runway_index: usize,
    ) -> Option<(ModelConditionFlags, ModelConditionFlags)> {
        match runway_index {
            0 => Some((
                ModelConditionFlags::DOOR_2_OPENING,
                ModelConditionFlags::DOOR_2_CLOSING,
            )),
            1 => Some((
                ModelConditionFlags::DOOR_3_OPENING,
                ModelConditionFlags::DOOR_3_CLOSING,
            )),
            2 => Some((
                ModelConditionFlags::DOOR_4_OPENING,
                ModelConditionFlags::DOOR_4_CLOSING,
            )),
            _ => None,
        }
    }

    pub(super) fn update_launch_waves(&mut self, state: &mut FlightDeckState, now: UnsignedInt) {
        let (
            num_cols,
            launch_ramp_frames,
            launch_wave_frames,
            catapult_fire_frames,
            lower_ramp_frames,
        ) = {
            let config = self.config.read();
            (
                config.num_cols.max(0) as usize,
                config.launch_ramp_frames,
                config.launch_wave_frames,
                config.catapult_fire_frames,
                config.lower_ramp_frames,
            )
        };

        let Some(owner_arc) = TheGameLogic::find_object_by_id(self.object_id) else {
            return;
        };
        let Ok(mut owner_guard) = owner_arc.write() else {
            return;
        };

        for i in 0..num_cols {
            let front_space = match state.parking_spaces.get(i) {
                Some(space) => space,
                None => continue,
            };

            let jet_id = front_space.object_id;
            let Some(jet_arc) = TheGameLogic::find_object_by_id(jet_id) else {
                continue;
            };
            let Ok(jet_guard) = jet_arc.read() else {
                continue;
            };

            if !Self::is_able_to_give_up_parking_space(&jet_guard, state, self.designated_command)
                && self.is_in_position_to_takeoff(&jet_guard, state)
                && self.has_takeoff_orders()
            {
                if state.next_launch_wave_frame[i] <= now {
                    if !state.ramp_up[i] {
                        state.ramp_up[i] = true;
                        state.ramp_up_frame[i] = now + launch_ramp_frames;
                        state.lower_ramp_frame[i] = NEVER;

                        if let Some((opening, closing)) = self.door_flags_for_runway(i) {
                            let _ =
                                owner_guard.clear_and_set_model_condition_flags(closing, opening);
                        }
                    }

                    if state.ramp_up[i] && state.ramp_up_frame[i] <= now {
                        self.propagate_order_to_specific_plane(&jet_guard);
                        state.next_launch_wave_frame[i] = now + launch_wave_frames;
                        state.catapult_system_frame[i] = now + catapult_fire_frames;
                        state.lower_ramp_frame[i] = now + lower_ramp_frames;
                    }
                }
            }

            if state.catapult_system_frame[i] <= now {
                let config = self.config.read();
                if let Some(template) = config
                    .runway_info
                    .get(i)
                    .and_then(|info| info.catapult_particle_system.as_deref())
                {
                    if let Some(manager) = TheParticleSystemManager::get() {
                        if let Some(system_id) = manager.create_particle_system(Some(template)) {
                            let runway = &state.runways[i];
                            manager
                                .set_particle_system_transform(system_id, &runway.start_transform);
                            manager.set_particle_system_position(system_id, &runway.start);
                        }
                    }
                }
                state.catapult_system_frame[i] = NEVER;
            }

            if state.ramp_up[i] && state.lower_ramp_frame[i] <= now {
                state.ramp_up[i] = false;
                if let Some((opening, closing)) = self.door_flags_for_runway(i) {
                    let _ = owner_guard.clear_and_set_model_condition_flags(opening, closing);
                }
            }
        }
    }

    /// Calculate best parking assignment
    pub fn calc_best_parking_assignment(
        &mut self,
        object_id: ObjectID,
    ) -> BehaviorResult<(Coord3D, Option<Int>, Option<Int>)> {
        let state = &mut self.state;

        let mut runway_index: Option<usize> = None;
        let mut my_index: Option<usize> = None;
        let mut my_pos = Coord3D::origin();

        for (index, space) in state.parking_spaces.iter().enumerate() {
            if space.object_id == object_id {
                runway_index = Some(space.runway_index);
                my_index = Some(index);
                my_pos = space.position;
                break;
            }
        }

        let Some(runway_index) = runway_index else {
            return Err(BehaviorError::ObjectNotFound { id: object_id });
        };
        let Some(my_index) = my_index else {
            return Err(BehaviorError::ObjectNotFound { id: object_id });
        };

        let mut best_index: Option<usize> = None;
        let mut best_jet_id: ObjectID = INVALID_OBJECT_ID;
        let mut check_for_plane_in_way = false;
        let mut target_pos = my_pos;

        for (index, space) in state.parking_spaces.iter().enumerate() {
            let non_idle_jet_id = space.object_id;

            if index == my_index {
                if let Some(best_index) = best_index {
                    let best_id = best_jet_id;
                    state.parking_spaces[my_index].object_id = best_id;
                    state.parking_spaces[best_index].object_id = object_id;
                    return Ok((target_pos, Some(my_index as Int), Some(best_index as Int)));
                }
                return Err(BehaviorError::NoAvailableParkingSpace);
            }

            if space.runway_index == runway_index {
                let can_take = if non_idle_jet_id == INVALID_OBJECT_ID {
                    true
                } else if let Some(jet_arc) = TheGameLogic::find_object_by_id(non_idle_jet_id) {
                    if let Ok(jet_guard) = jet_arc.read() {
                        Self::is_able_to_give_up_parking_space(
                            &jet_guard,
                            state,
                            self.designated_command,
                        )
                    } else {
                        false
                    }
                } else {
                    true
                };

                if can_take {
                    if !check_for_plane_in_way {
                        best_index = Some(index);
                        best_jet_id = non_idle_jet_id;
                        check_for_plane_in_way = true;
                        target_pos = space.position;
                    }
                } else if check_for_plane_in_way {
                    check_for_plane_in_way = false;
                    target_pos = my_pos;
                    best_index = None;
                }
            }
        }

        Err(BehaviorError::NoAvailableParkingSpace)
    }

    /// Set rally point
    pub fn set_rally_point(&self, position: Option<Coord3D>) {
        let _ = position;
    }

    /// Get approach height
    pub fn get_approach_height(&self) -> f32 {
        self.config.read().approach_height
    }

    /// Get landing deck height offset
    pub fn get_landing_deck_height_offset(&self) -> f32 {
        self.config.read().landing_deck_height_offset
    }

    pub fn ai_do_command(
        &mut self,
        command: AiCommandType,
        position: Option<Coord3D>,
        target: Option<ObjectID>,
        source: CommandSourceType,
    ) {
        if source == CommandSourceType::FromAi {
            return;
        }

        match command {
            AiCommandType::GuardPosition
            | AiCommandType::AttackPosition
            | AiCommandType::AttackMoveToPosition => {
                self.designated_target = INVALID_OBJECT_ID;
                self.designated_position = position.unwrap_or_else(Coord3D::origin);
                self.designated_command = command;
            }
            AiCommandType::ForceAttackObject | AiCommandType::AttackObject => {
                self.designated_target = target.unwrap_or(INVALID_OBJECT_ID);
                self.designated_position = Coord3D::origin();
                self.designated_command = command;
            }
            AiCommandType::Idle => {
                self.designated_target = INVALID_OBJECT_ID;
                self.designated_position = Coord3D::origin();
                self.designated_command = command;
            }
            _ => {
                self.designated_command = AiCommandType::NoCommand;
            }
        }

        let state = &self.state;
        self.propagate_orders_to_planes(state);
    }

    fn is_able_to_give_up_parking_space(
        jet: &GameObject,
        state: &FlightDeckState,
        designated_command: AiCommandType,
    ) -> Bool {
        if jet.is_airborne_target() {
            return true;
        }

        let Some(ai_arc) = jet.get_ai() else {
            return false;
        };
        let Ok(mut ai) = ai_arc.lock() else {
            return false;
        };

        if !ai.is_idle() && !ai.is_taxiing_to_parking() {
            let pending = ai.get_pending_command_type();
            if pending == Some(crate::ai::AiCommandType::Enter)
                || designated_command == crate::ai::AiCommandType::Idle
            {
                ai.purge_pending_command();
                return false;
            }

            for runway in &state.runways {
                if runway.in_use_by_for_takeoff == jet.get_id() {
                    return false;
                }
            }

            return true;
        }

        false
    }

    fn is_in_position_to_takeoff(&self, jet: &GameObject, state: &FlightDeckState) -> Bool {
        if jet.get_ai().is_none() {
            return false;
        }

        let num_cols = self.config.read().num_cols.max(0) as usize;
        let row_limit = num_cols.min(state.parking_spaces.len());
        for space in state.parking_spaces.iter().take(row_limit) {
            if space.object_id == jet.get_id() {
                let dist_sqr = ThePartitionManager::get_distance_squared_to_pos(
                    jet,
                    &space.position,
                    FROM_CENTER_2D,
                );
                if dist_sqr < 10.0 {
                    return true;
                }
                return false;
            }
        }

        false
    }

    fn is_able_to_move_forward(jet: &GameObject) -> Bool {
        let Some(ai_arc) = jet.get_ai() else {
            return false;
        };
        let Ok(ai) = ai_arc.lock() else {
            return false;
        };

        !jet.is_airborne_target() && (ai.is_idle() || ai.is_reloading())
    }
}
