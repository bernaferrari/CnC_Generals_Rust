//! Reinforcement teams, transport admission and payload delivery.
use super::*;

impl GameLogic {
    pub(in super::super) fn host_script_create_reinforcement_team_with_effects(
        &mut self,
        team_name: &str,
        waypoint_name: &str,
        interpreter: Option<crate::game_logic::ScriptExecution<'_>>,
        ui: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) {
        let Some(dest) = self.host_script_waypoint_position(waypoint_name) else {
            return;
        };
        let mut origin = dest;
        let (start, transport, units, team_starts_full, transports_exit) = {
            let Ok(factory) = self.team_factory.lock() else {
                return;
            };
            let Some(proto) = factory.find_team_prototype(team_name) else {
                return;
            };
            (
                proto.get_start_reinforce_waypoint().to_string(),
                proto.get_transport_unit_type().to_string(),
                proto
                    .units_info()
                    .iter()
                    .filter(|unit| unit.max_units >= 1 && !unit.unit_thing_name.is_empty())
                    .map(|unit| (unit.unit_thing_name.to_string(), unit.max_units))
                    .collect::<Vec<_>>(),
                proto.get_team_starts_full(),
                proto.get_transports_exit(),
            )
        };
        let mut need_to_move_to_destination = false;
        if !start.is_empty() {
            if let Some(start_pos) = self.host_script_waypoint_position(&start) {
                need_to_move_to_destination = start_pos.x != dest.x || start_pos.z != dest.z;
                origin = start_pos;
            }
        }
        if let Err(error) =
            self.require_owned_team_creation_interpreter(team_name, true, interpreter)
        {
            log::error!("reinforcement Team creation failed: {error}");
            return;
        }
        // C++510 creates one inactive instance before any transport/member.
        let created =
            lock_factory(&self.team_factory).create_inactive_team_with_owned_effects(team_name);
        let Some((team, effects)) = created else {
            return;
        };
        let identity = read_or_recover(&team).get_id();
        if let Err(error) = self.run_owned_team_creation_actions(&team, effects, interpreter, ui) {
            log::error!("reinforcement creation callback failed: {error}");
            return;
        }
        let current = lock_factory(&self.team_factory)
            .instances()
            .find_by_id(identity);
        if current.is_none_or(|current| !std::sync::Arc::ptr_eq(&current, &team)) {
            return;
        }
        let Some(controller) = read_or_recover(&team).get_controlling_player_id() else {
            return;
        };

        // C++ creates the reinforcement transport first because its
        // DeliverPayload module decides whether every payload is wrapped.
        let mut primary_transport = None;
        let mut transport_template = None;
        let mut has_deliver_payload = false;
        let mut deliver_payload_data = None;
        let mut put_in_container = None;
        if !transport.is_empty() {
            if let Some(id) = self.create_object_on_exact_script_team_with_effects(
                &transport,
                controller,
                team_name,
                identity,
                origin,
                false,
                interpreter,
                ui,
            ) {
                primary_transport = Some(id);
                if let Some(object) = self.objects.get_mut(&id) {
                    object.set_orientation_with_partition_owner(0.0, &mut self.partition_manager);
                }
                if let Some(object) = self.objects.get(&id) {
                    transport_template = Some(object.get_template().clone());
                    if object.authors_behavior_module("DeliverPayloadAIUpdate") {
                        has_deliver_payload = true;
                        deliver_payload_data = object
                            .get_template()
                            .authored_module_data::<game_engine::common::thing::deliver_payload_ai_data::DeliverPayloadAIUpdateModuleData>(
                                "DeliverPayloadAIUpdate",
                            )
                            .map(|data| (*data).clone());
                        put_in_container = deliver_payload_data
                            .as_ref()
                            .map(|data| data.put_in_container_name.to_string())
                            .filter(|name| !name.is_empty());
                    }
                }
            }
        }

        // C++ unit rows: X advances by 2.25 times the object's geometry
        // radius, Z samples terrain at the final X/Y, and each completed row
        // advances source-Y by two radii.  Host vectors are X/height/Z.
        let mut row_origin = origin;
        for (thing, count) in units {
            let mut pos = row_origin;
            let mut row_radius = 0.0f32;
            let mut last_spawned = false;
            for index in 0..count {
                last_spawned = false;
                let Some(id) = self.create_object_on_exact_script_team_with_effects(
                    &thing,
                    controller,
                    team_name,
                    identity,
                    row_origin,
                    false,
                    interpreter,
                    ui,
                ) else {
                    continue;
                };
                let Some(radius) = self
                    .objects
                    .get(&id)
                    .map(|object| object.geometry_info().major_radius)
                else {
                    continue;
                };
                pos = row_origin;
                pos.x = row_origin.x + 2.25 * index as f32 * radius;
                pos.y = self.raw_terrain_ground_height_at(pos);
                let frame = self.timing.frame;
                if let Some(object) = self.objects.get_mut(&id) {
                    object.set_position_with_partition_owner(
                        pos,
                        frame,
                        ui,
                        &mut self.partition_manager,
                    );
                    object.set_orientation_with_partition_owner(0.0, &mut self.partition_manager);
                }
                row_radius = radius;
                last_spawned = true;
            }
            if last_spawned {
                row_origin.z = pos.z + 2.0 * row_radius;
            }
        }

        // TeamStartsFull first partitions loadable units into transports that
        // already belong to the team.  The scripted reinforcement transport is
        // explicitly excluded from this partition pass.
        if team_starts_full {
            use game_engine::common::partition_solver::{
                BinPartitionSolver, EntriesVec, SolutionType, SpacesVec,
            };

            let member_ids = read_or_recover(&team).get_members().to_vec();
            let mut unit_entries = EntriesVec::new();
            let mut transport_spaces = SpacesVec::new();
            for member in member_ids {
                if primary_transport.is_some_and(|transport| transport.0 == member) {
                    continue;
                }
                let Some(object) = self.host_object(ObjectId(member)) else {
                    continue;
                };
                if object.is_kind_of(crate::game_logic::KindOf::Transport) {
                    let capacity = object.transit.passengers.max_transport;
                    if object.can_contain() && capacity > 0 {
                        transport_spaces.push((member, capacity.min(u32::MAX as usize) as u32));
                    }
                } else {
                    let slots = object.transport_slot_count();
                    unit_entries.push((
                        member,
                        if slots == 0 {
                            0x7fffff
                        } else {
                            slots.min(u32::MAX as usize) as u32
                        },
                    ));
                }
            }
            let mut partition =
                BinPartitionSolver::new(unit_entries, transport_spaces, SolutionType::PreferFastSolution);
            partition.solve();
            for (unit, trans) in partition.get_solution() {
                self.reinforcement_add_to_contain_with_effects(
                    ObjectId(*trans),
                    ObjectId(*unit),
                    ui,
                );
            }
        }

        // Load everything left over into the scripted transport.  Capacity is
        // tested before insertion; a full transport causes another transport
        // to be created beside the destination before this payload is wrapped
        // and loaded.
        if let Some(mut current_transport) = primary_transport {
            let mut transport_count = 1i32;
            let member_ids = read_or_recover(&team).get_members().to_vec();
            for member in member_ids {
                let id = ObjectId(member);
                let Some(object) = self.host_object(id) else {
                    continue;
                };
                if transport_template.as_ref().is_some_and(|template| {
                    object.get_template().is_equivalent_to(template)
                }) || object.transit.contained_by.is_some()
                {
                    continue;
                }
                if !self.reinforcement_valid_container_for(current_transport, id, false) {
                    continue;
                }
                let Some(radius) = self
                    .host_object(current_transport)
                    .map(|transport| transport.geometry_info().major_radius)
                else {
                    continue;
                };
                let mut pos = dest;
                pos.x += transport_count as f32 * radius;
                pos.y = self.raw_terrain_ground_height_at(pos);
                if !self.reinforcement_valid_container_for(current_transport, id, true) {
                    if let Some(new_transport) = self.create_object_on_exact_script_team_with_effects(
                        &transport,
                        controller,
                        team_name,
                        identity,
                        pos,
                        false,
                        interpreter,
                        ui,
                    ) {
                        current_transport = new_transport;
                        transport_count += 1;
                        if let Some(object) = self.objects.get_mut(&new_transport) {
                            object.set_orientation_with_partition_owner(
                                0.0,
                                &mut self.partition_manager,
                            );
                        }
                    }
                }

                let mut payload = id;
                if let Some(container_template) = put_in_container.as_deref() {
                    if let Some(container) = self.create_object_on_exact_script_team_with_effects(
                        container_template,
                        controller,
                        team_name,
                        identity,
                        pos,
                        false,
                        interpreter,
                        ui,
                    ) {
                        if self.parachute_can_contain(container, id) {
                            match self.attach_parachute_rider_owned(container, id, ui) {
                                Ok(true) => payload = container,
                                Ok(false) => {}
                                Err(error) => {
                                    log::error!("reinforcement PutInContainer failed: {error}");
                                }
                            }
                        }
                    }
                }
                self.reinforcement_add_to_contain_with_effects(current_transport, payload, ui);
            }
        }

        // Validate that creation callbacks did not replace or destroy the
        // receiving team before issuing orders.  C++ activates a transported
        // reinforcement team only when its transport evacuates; a team with
        // no transport is activated here, immediately before the group move.
        let team_is_current = lock_factory(&self.team_factory)
            .instances()
            .find_by_id(identity)
            .is_some_and(|current| std::sync::Arc::ptr_eq(&current, &team));
        if !team_is_current {
            return;
        }

        let member_ids = read_or_recover(&team).get_members().to_vec();
        if primary_transport.is_some() {
            for member in member_ids {
                let id = ObjectId(member);
                let Some((is_transport, is_held, has_ai)) = self.host_object(id).map(|object| {
                    (
                        transport_template.as_ref().is_some_and(|template| {
                            object.get_template().is_equivalent_to(template)
                        }),
                        object.status.disabled_held,
                        object.has_ai_update_interface(),
                    )
                }) else {
                    continue;
                };
                if is_transport {
                    if has_deliver_payload {
                        self.start_reinforcement_deliver_payload_with_effects(
                            id,
                            dest,
                            deliver_payload_data.as_ref(),
                            ui,
                        );
                    } else if has_ai {
                        let _ = self.apply_unit_locomotor_set(id, "normal");
                        let mut executor = crate::command_executor::CommandExecutor::new_with_effects(
                            self,
                            0,
                            ui.reborrow(),
                        );
                        let _ = executor.execute_move_to_and_evacuate_with_source(
                            &[id],
                            dest,
                            transports_exit,
                            crate::game_logic::host_command_button_hunt::HUNT_CMD_FROM_SCRIPT,
                        );
                    }
                } else if !is_held && has_ai {
                    let _ = self.apply_unit_locomotor_set(id, "normal");
                    let _ = self.unit_command_script_move_to(id, dest);
                }
            }
        } else {
            write_or_recover(&team).set_active();
            if need_to_move_to_destination {
                let group = self.create_team_ai_group(&member_ids);
                let ordered_members = self.ai_group_members(group);
                let mut executor = crate::command_executor::CommandExecutor::new_with_effects(
                    self,
                    0,
                    ui.reborrow(),
                );
                let _ = executor.execute_script_team_move(&ordered_members, dest);
            }
        }
    }

    /// TransportContain::isValidContainerFor as used by reinforcements.  This
    /// is a direct container query, not a player Enter action: no distance,
    /// shroud, or command-source gate applies.
    fn reinforcement_valid_container_for(
        &self,
        container_id: ObjectId,
        rider_id: ObjectId,
        check_capacity: bool,
    ) -> bool {
        if container_id == rider_id {
            return false;
        }
        let (Some(container), Some(rider)) = (
            self.host_object(container_id),
            self.host_object(rider_id),
        ) else {
            return false;
        };
        let validation_rider_id = if rider.thing().template.transport.contain_module.kind
            == crate::game_logic::ContainModuleKind::Parachute
        {
            rider.contained_unit_ids().first().copied().unwrap_or(rider_id)
        } else {
            rider_id
        };
        let Some(validation_rider) = self.host_object(validation_rider_id) else {
            return false;
        };
        if !container.can_contain()
            || !container
                .thing()
                .template
                .transport.contain_module
                .kind_masks_admit(validation_rider.kind_of_cpp_mask())
        {
            return false;
        }
        let relationship = self.normal_enter_relationship(validation_rider, container);
        if !container.allows_normal_enter_for_relationship(relationship) {
            return false;
        }
        if container.normal_enter_requires_exact_controller()
            && !self.normal_enter_controller_matches(validation_rider, container)
        {
            return false;
        }
        let Some(slots) = self.effective_transport_slot_count(validation_rider_id) else {
            return false;
        };
        if slots == 0 {
            return false;
        }
        if !check_capacity {
            return true;
        }
        let capacity = container.transit.passengers.max_transport;
        if capacity == 0 {
            return false;
        }
        let mut used = 0usize;
        for occupant in container.contained_unit_ids() {
            let Some(occupant_slots) = self.effective_transport_slot_count(*occupant) else {
                return false;
            };
            used = used.saturating_add(occupant_slots);
        }
        used.saturating_add(slots) <= capacity
    }

    /// OpenContain::addToContain for reinforcement creation: list insertion,
    /// world removal, TransportContain onContaining, owner stamp, and load
    /// sound, without fabricating an Enter path.
    pub(in crate::game_logic) fn reinforcement_add_to_contain_with_effects(
        &mut self,
        container_id: ObjectId,
        rider_id: ObjectId,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> bool {
        let (Some(container), Some(rider)) = (
            self.host_object(container_id),
            self.host_object(rider_id),
        ) else {
            return false;
        };
        if rider.transit.contained_by.is_some() {
            return false;
        }
        let enclosing = container.is_enclosing_container_for(rider);
        let container_pos = container.get_position();
        if !self
            .objects
            .get_mut(&container_id)
            .is_some_and(|container| container.add_occupant(rider_id))
        {
            return false;
        }
        self.set_owned_containment_with_track_effects(
            rider_id,
            container_id,
            enclosing,
            effects,
        );
        let frame = self.timing.frame;
        let _ = self.set_owned_object_position_with_effects(
            rider_id,
            container_pos,
            frame,
            effects,
        );
        if !self.apply_owned_transport_contain_on_enter(container_id, rider_id, effects) {
            return false;
        }
        self.stamp_player_who_entered(container_id, rider_id);
        self.play_container_enter_sound(container_id, effects);
        true
    }

    /// Begin DeliverPayloadAIUpdate's scripted-reinforcement delivery order.
    /// The persistent carrier state is the same authored delivery approach /
    /// door-delay / staggered-release / departure machine used by retail
    /// DeliverPayload carriers; reinforcement releases existing passengers
    /// rather than spawning a visible artillery shell.
    fn start_reinforcement_deliver_payload_with_effects(
        &mut self,
        id: ObjectId,
        destination: glam::Vec3,
        data: Option<&game_engine::common::thing::deliver_payload_ai_data::DeliverPayloadAIUpdateModuleData>,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) {
        use crate::game_logic::host_artillery_barrage_flight::{
            ArtilleryPayload, HostArtilleryBarrageFlightData,
        };
        use crate::game_logic::special_power_strikes::ArtilleryBarrageScienceTier;
        use game_engine::common::game_common::SECONDS_PER_LOGICFRAME_REAL;

        let Some(object) = self.host_object(id) else {
            return;
        };
        let launch = object.get_position();
        let wing_physics = object.motion.locomotor.loco_appearance == crate::game_logic::LocomotorAppearance::Wings
            && object.motion.locomotor.selected_locomotor_definition.is_some()
            && object.authors_behavior_module("PhysicsBehavior")
            && object.authors_behavior_module("DeliverPayloadAIUpdate");
        let speed_per_frame = object.effective_max_speed() * SECONDS_PER_LOGICFRAME_REAL;
        let mut flight = HostArtilleryBarrageFlightData::start(
            launch,
            destination,
            ArtilleryBarrageScienceTier::Level1,
        );
        flight.aim = destination;
        flight.payload = Some(ArtilleryPayload::ReinforcementPassengers);
        flight.delivery_distance = data.map_or(0.0, |data| data.max_distance_to_target);
        flight.pre_open_distance = 0.0;
        flight.speed_per_frame = speed_per_frame;
        flight.map_min = self.battle.bounds.world_min;
        flight.map_max = self.battle.bounds.world_max;
        if let Some(data) = data {
            // INI DropOffset/DropVariance are source X/Y/Z vectors; the host
            // uses X/height/Z.
            flight.reinforcement_drop_offset = glam::Vec3::new(
                data.drop_offset.x,
                data.drop_offset.z,
                data.drop_offset.y,
            );
            flight.reinforcement_drop_variance = glam::Vec3::new(
                data.drop_variance.x,
                data.drop_variance.z,
                data.drop_variance.y,
            );
        }
        flight.start_authored_delivery(
            data.map_or(0, |data| data.door_delay),
            data.map_or(0, |data| data.drop_delay),
            data.map_or(0, |data| data.max_number_attempts),
        );
        if wing_physics {
            flight.enable_wing_physics();
        }
        if let Some(object) = self.objects.get_mut(&id) {
            object.aircraft.flights.artillery_barrage_transport = Some(Box::new(flight));
        }
        if wing_physics {
            self.issue_artillery_aircraft_move(id, destination);
        }
        let radius = data.map_or(0.0, |data| data.delivery_decal_radius);
        let has_decal_texture = data.is_some_and(|data| {
            !data.delivery_decal_template.texture_name.is_empty()
        });
        if radius > 0.0 && has_decal_texture {
            let _ = self.create_delivery_radius_decal_with_effects(id, destination, radius, effects);
        }
    }
}
