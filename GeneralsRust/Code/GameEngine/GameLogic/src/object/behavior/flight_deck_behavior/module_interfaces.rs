use super::*;

/// Wave 311: host-only path has no dual-world factory objects.
#[inline]
fn dual_world_registry_unavailable() -> bool {
    crate::object::registry::OBJECT_REGISTRY.is_empty()
}

impl FlightDeckBehavior {
    /// Process object exit
    fn process_object_exit(&mut self, object_id: ObjectID) -> BehaviorResult<()> {
        let mut pp_info = SharedPPInfo::default();
        let parking_offset = if let Some(arc) = TheGameLogic::find_object_by_id(object_id) {
            if let Ok(guard) = arc.read() {
                if let Some(ai) = guard.get_ai() {
                    if let Ok(ai_guard) = ai.lock() {
                        ai_guard.get_parking_offset()
                    } else {
                        0.0
                    }
                } else {
                    0.0
                }
            } else {
                0.0
            }
        } else {
            0.0
        };

        if !self.reserve_space(object_id, parking_offset, &mut pp_info) {
            return Err(BehaviorError::NoAvailableParkingSpace);
        }

        let (creation_locations, start_orient) = {
            let state = &self.state;
            let space_index = state
                .parking_spaces
                .iter()
                .position(|space| space.object_id == object_id)
                .ok_or(BehaviorError::NoAvailableParkingSpace)?;
            let runway_index = state.parking_spaces[space_index].runway_index;
            let runway = state
                .runways
                .get(runway_index)
                .ok_or(BehaviorError::NoAvailableRunway)?;
            (runway.creation_locations.clone(), runway.start_orient)
        };

        if creation_locations.is_empty() {
            return Err(BehaviorError::NoAvailableRunway);
        }

        let creation_pos = creation_locations[0];
        let heading = start_orient;

        let Some(object_arc) = TheGameLogic::find_object_by_id(object_id) else {
            return Err(BehaviorError::ObjectNotFound { id: object_id });
        };
        let Ok(mut object_guard) = object_arc.write() else {
            return Err(BehaviorError::ObjectNotFound { id: object_id });
        };

        let _ = object_guard.set_position(&creation_pos);
        let _ = object_guard.set_orientation(heading);
        let ai_store = the_ai();
        if let Ok(ai_guard) = ai_store.read() {
            if let Some(pf_arc) = ai_guard.pathfinder() {
                if let Ok(mut pf) = pf_arc.write() {
                    pf.add_object_to_map(object_id, &[creation_pos], false);
                }
            }
        }

        if let Some(ai) = object_guard.get_ai() {
            let mut exit_path = Vec::with_capacity(1);
            exit_path.push(pp_info.parking_space);
            ai.ai_follow_exit_production_path(
                &exit_path,
                Some(self.object_id),
                CommandSourceType::FromAi,
            );
        }

        Ok(())
    }
}

impl ModuleExitInterface for FlightDeckBehavior {
    fn can_exit(&self, _object_id: ObjectID) -> Bool {
        true
    }

    fn exit(&mut self, object_id: ObjectID) -> Bool {
        let _ = object_id;
        true
    }

    fn reserve_door_for_exit(
        &mut self,
        _spawner: Option<&crate::object::Object>,
        _spawn: Option<&crate::object::Object>,
    ) -> ModuleExitDoorType {
        ModuleExitDoorType::Door1
    }

    fn unreserve_door_for_exit(&mut self, _door: ModuleExitDoorType) {
        // No-op: flight deck does not use door reservation clearing.
    }

    fn exit_object_via_door(
        &mut self,
        obj_id: ObjectID,
        door: ModuleExitDoorType,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        // Wave 311: empty dual-world → Ok(()).
        if dual_world_registry_unavailable() {
            return Ok(());
        }

        let Some(obj) = crate::helpers::TheGameLogic::find_object_by_id(obj_id)
            .or_else(|| crate::object::registry::OBJECT_REGISTRY.get_object(obj_id))
        else {
            return Ok(());
        };

        if matches!(
            door,
            ModuleExitDoorType::None | ModuleExitDoorType::NoneAvailable
        ) {
            return Ok(());
        }

        let object_id = obj
            .read()
            .map(|guard| guard.get_id())
            .unwrap_or(INVALID_OBJECT_ID);
        let _ = self.process_object_exit(object_id);
        Ok(())
    }

    fn exit_object_by_budding(
        &mut self,
        _obj_id: ObjectID,
        _host_id: Option<ObjectID>,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        Ok(())
    }
}

impl game_engine::common::thing::module::ProductionExitBehavior for FlightDeckBehavior {
    fn can_exit(&self, object_id: ObjectID) -> bool {
        ModuleExitInterface::can_exit(self, object_id)
    }

    fn exit(&mut self, object_id: ObjectID) -> bool {
        ModuleExitInterface::exit(self, object_id)
    }

    fn get_rally_point(&self) -> Result<Option<Coord3D>, Box<dyn std::error::Error + Send + Sync>> {
        ModuleExitInterface::get_rally_point(self)
    }

    fn get_exit_position(&self, exit_position: &mut Coord3D) -> bool {
        ModuleExitInterface::get_exit_position(self, exit_position)
    }

    fn get_natural_rally_point(&self, rally_point: &mut Coord3D, offset: bool) -> bool {
        ModuleExitInterface::get_natural_rally_point(self, rally_point, offset)
    }

    fn reserve_door_for_exit(&mut self) -> game_engine::common::thing::module::ExitDoorType {
        // Every production implementation exposed through this seam ignores
        // the legacy borrowed spawner/spawn inputs while reserving doors.
        ModuleExitInterface::reserve_door_for_exit(self, None, None)
    }

    fn unreserve_door_for_exit(&mut self, door: game_engine::common::thing::module::ExitDoorType) {
        ModuleExitInterface::unreserve_door_for_exit(self, door)
    }

    fn exit_object_via_door(
        &mut self,
        obj_id: ObjectID,
        door: game_engine::common::thing::module::ExitDoorType,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        ModuleExitInterface::exit_object_via_door(self, obj_id, door)
    }

    fn exit_object_in_a_hurry(
        &mut self,
        obj_id: ObjectID,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        ModuleExitInterface::exit_object_in_a_hurry(self, obj_id)
    }

    fn exit_object_by_budding(
        &mut self,
        obj_id: ObjectID,
        host_id: Option<ObjectID>,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        ModuleExitInterface::exit_object_by_budding(self, obj_id, host_id)
    }

    fn use_spawn_rally_point(&self) -> bool {
        ModuleExitInterface::use_spawn_rally_point(self)
    }

    fn is_exit_busy(&self) -> bool {
        ModuleExitInterface::is_exit_busy(self)
    }
}

impl DieModuleInterface for FlightDeckBehavior {
    fn on_die(
        &mut self,
        _damage_info: &crate::damage::DamageInfo,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        let _ = FlightDeckBehavior::kill_all_parked_units(self);
        Ok(())
    }
}

impl UpdateModuleInterface for FlightDeckBehavior {
    fn update(&mut self) -> Result<UpdateSleepTime, Box<dyn std::error::Error + Send + Sync>> {
        let current_frame = TheGameLogic::get_frame();
        match FlightDeckBehavior::update(self, current_frame) {
            Ok(sleep) => Ok(sleep),
            Err(_) => Ok(UPDATE_SLEEP_NONE),
        }
    }
}

impl game_engine::common::thing::module::ProductionRallyPointBehavior for FlightDeckBehavior {
    fn set_production_rally_point(&mut self, pos: &Coord3D) {
        self.set_rally_point(Some(*pos));
    }
}

impl game_engine::common::thing::module::FlightDeckCommandBehavior for FlightDeckBehavior {
    fn ai_do_command(
        &mut self,
        command: AiCommandType,
        position: Option<generals_game_domain::primitives::Coord3D>,
        target: Option<ObjectID>,
        source: CommandSourceType,
    ) {
        FlightDeckBehavior::ai_do_command(self, command, position, target, source);
    }
}

impl crate::modules::ProductionRallyBehavior for FlightDeckBehavior {
    fn as_flight_deck_behavior(
        &mut self,
    ) -> Option<&mut crate::object::behavior::flight_deck_behavior::FlightDeckBehavior> {
        Some(self)
    }
}

impl BehaviorModuleInterface for FlightDeckBehavior {
    fn get_module_name(&self) -> &'static str {
        "FlightDeckBehavior"
    }

    fn get_update(&mut self) -> Option<&mut dyn UpdateModuleInterface> {
        Some(self)
    }

    fn get_update_exit_interface(&mut self) -> Option<&mut dyn ModuleExitInterface> {
        Some(self)
    }

    fn get_parking_place_behavior_interface(
        &mut self,
    ) -> Option<&mut dyn SharedParkingPlaceBehaviorInterface> {
        Some(self)
    }

    fn get_parking_place_owner_control_interface(
        &mut self,
    ) -> Option<&mut dyn crate::object::behavior::behavior_module::ParkingPlaceOwnerControlInterface>
    {
        Some(self)
    }

    fn get_die(&mut self) -> Option<&mut dyn DieModuleInterface> {
        Some(self)
    }

    fn as_production_rally_kind(&mut self) -> Option<&mut dyn ProductionRallyBehavior> {
        Some(self)
    }
}

impl crate::object::behavior::behavior_module::ParkingPlaceOwnerControlInterface
    for FlightDeckBehavior
{
    fn defect_all_parked_units(
        &mut self,
        new_team: Arc<RwLock<SharedTeam>>,
        detection_time: UnsignedInt,
    ) {
        let _ = FlightDeckBehavior::defect_all_parked_units(self, new_team, detection_time);
    }
}

impl game_engine::common::thing::module::ParkingPlaceBehavior for FlightDeckBehavior {
    fn should_reserve_door_when_queued(&self, _produced_at_helipad: bool) -> bool {
        true
    }

    fn has_available_space_for(&self, _produced_at_helipad: bool) -> bool {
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

    fn has_reserved_space(&self, id: ObjectID) -> bool {
        SharedParkingPlaceBehaviorInterface::has_reserved_space(self, id)
    }

    fn get_space_index(&self, id: ObjectID) -> Int {
        SharedParkingPlaceBehaviorInterface::get_space_index(self, id)
    }

    fn reserve_space(
        &mut self,
        id: ObjectID,
        parking_offset: Real,
        info: &mut game_engine::common::thing::module::ParkingPlaceInfo,
    ) -> bool {
        SharedParkingPlaceBehaviorInterface::reserve_space(self, id, parking_offset, info)
    }

    fn release_space(&mut self, id: ObjectID) {
        SharedParkingPlaceBehaviorInterface::release_space(self, id)
    }

    fn reserve_runway(&mut self, id: ObjectID, for_landing: bool) -> bool {
        SharedParkingPlaceBehaviorInterface::reserve_runway(self, id, for_landing)
    }

    fn calc_pp_info(
        &self,
        id: ObjectID,
        info: &mut game_engine::common::thing::module::ParkingPlaceInfo,
    ) {
        SharedParkingPlaceBehaviorInterface::calc_pp_info(self, id, info)
    }

    fn release_runway(&mut self, id: ObjectID) {
        SharedParkingPlaceBehaviorInterface::release_runway(self, id)
    }

    fn get_runway_count(&self) -> Int {
        SharedParkingPlaceBehaviorInterface::get_runway_count(self)
    }

    fn get_runway_reservation(
        &mut self,
        runway: Int,
        reservation_type: game_engine::common::thing::module::RunwayReservationType,
    ) -> ObjectID {
        SharedParkingPlaceBehaviorInterface::get_runway_reservation(self, runway, reservation_type)
    }

    fn transfer_runway_reservation_to_next_in_line_for_takeoff(&mut self, id: ObjectID) {
        SharedParkingPlaceBehaviorInterface::transfer_runway_reservation_to_next_in_line_for_takeoff(
            self, id,
        )
    }

    fn get_approach_height(&self) -> Real {
        SharedParkingPlaceBehaviorInterface::get_approach_height(self)
    }

    fn get_landing_deck_height_offset(&self) -> Real {
        SharedParkingPlaceBehaviorInterface::get_landing_deck_height_offset(self)
    }

    fn set_healee(&mut self, healee: Option<ObjectID>, add: bool) {
        SharedParkingPlaceBehaviorInterface::set_healee(self, healee, add)
    }

    fn kill_all_parked_units(&mut self) {
        SharedParkingPlaceBehaviorInterface::kill_all_parked_units(self)
    }

    fn calc_best_parking_assignment(
        &mut self,
        id: ObjectID,
        pos: &mut Coord3D,
        old_index: Option<&mut Int>,
        new_index: Option<&mut Int>,
    ) -> bool {
        SharedParkingPlaceBehaviorInterface::calc_best_parking_assignment(
            self, id, pos, old_index, new_index,
        )
    }

    fn get_taxi_locations(&self, id: ObjectID) -> Option<&Vec<Coord3D>> {
        SharedParkingPlaceBehaviorInterface::get_taxi_locations(self, id)
    }

    fn get_creation_locations(&self, id: ObjectID) -> Option<&Vec<Coord3D>> {
        SharedParkingPlaceBehaviorInterface::get_creation_locations(self, id)
    }
}

impl Module for FlightDeckBehaviorModule {
    fn get_parking_place_behavior(
        &mut self,
    ) -> Option<&mut dyn game_engine::common::thing::module::ParkingPlaceBehavior> {
        Some(self.behavior_mut())
    }

    fn get_flight_deck_command_behavior(
        &mut self,
    ) -> Option<&mut dyn game_engine::common::thing::module::FlightDeckCommandBehavior> {
        Some(self.behavior_mut())
    }

    fn get_production_rally_point_behavior(
        &mut self,
    ) -> Option<&mut dyn game_engine::common::thing::module::ProductionRallyPointBehavior> {
        Some(self.behavior_mut())
    }

    fn get_production_exit_behavior(
        &mut self,
    ) -> Option<&mut dyn game_engine::common::thing::module::ProductionExitBehavior> {
        Some(self.behavior_mut())
    }

    fn get_module_name_key(&self) -> NameKeyType {
        self.module_name_key
    }

    fn get_module_tag_name_key(&self) -> NameKeyType {
        self.module_data.read().get_module_tag_name_key()
    }

    fn get_module_data(&self) -> game_engine::common::thing::module::ModuleDataRead<'_> {
        game_engine::common::thing::module::ModuleDataRead::shared(&self.module_data)
    }

    /// C++ `UpdateModule : Module` interface query
    /// (`Module::DynamicInterfaceCast(ModuleInterfaceType::UPDATE)`): forwards
    /// to the wrapped behavior's per-frame hooks. Replaces the former
    /// `as_any().downcast_mut::<Self>()` branch in `ModuleUpdateProxy`.
    fn get_update_module_interface(
        &mut self,
    ) -> Option<&mut dyn game_engine::common::thing::update_module::UpdateModuleInterface> {
        Some(self.behavior_mut())
    }

    /// Sleepy-update subset (disabled-state mask + phase hint); see
    /// `Module::get_sleepy_update_interface` for why this set is narrower than
    /// the full update interface.
    fn get_sleepy_update_interface(
        &mut self,
    ) -> Option<&mut dyn game_engine::common::thing::update_module::UpdateModuleInterface> {
        Some(self.behavior_mut())
    }

    /// C++ `UpdateModule` initial wake frame, reached through the typed
    /// `Module::get_initial_wake_frame()` accessor instead of the former
    /// `as_any().downcast_ref::<Self>()` chain in `initial_update_wake_frame`.
    fn get_initial_wake_frame(&mut self) -> Option<u32> {
        Some(self.initial_wake_frame())
    }
}
