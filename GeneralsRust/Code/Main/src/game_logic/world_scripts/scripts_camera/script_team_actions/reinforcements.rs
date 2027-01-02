//! Reinforcement teams, transport admission and payload delivery.
use super::*;
use crate::game_logic::game_logic::world_objects::SpawnTeam;
use crate::game_logic::{Object, ScriptPresentationEffects};
use game_engine::common::thing::deliver_payload_ai_data::DeliverPayloadAIUpdateModuleData;

/// All members, extra transports and parachutes belong to the same inactive
/// team instance, even when a creation callback changes the script context.
struct ReinforcementTeam<'a> {
    name: &'a str,
    identity: u32,
    controller: u32,
    transport: &'a str,
    interpreter: Option<&'a crate::game_logic::ScriptInterpreter>,
}

impl ReinforcementTeam<'_> {
    fn spawn(
        &self,
        world: &mut GameLogic,
        template: &str,
        pos: glam::Vec3,
        ui: &mut ScriptPresentationEffects<'_>,
    ) -> Option<ObjectId> {
        world.create_object_on_exact_script_team_with_effects(
            template,
            self.controller,
            SpawnTeam::pending(self.name, self.identity),
            pos,
            self.interpreter,
            ui,
        )
    }

    fn spawn_transport(
        &self,
        world: &mut GameLogic,
        pos: glam::Vec3,
        ui: &mut ScriptPresentationEffects<'_>,
    ) -> Option<ObjectId> {
        if self.transport.is_empty() {
            return None;
        }
        let id = self.spawn(world, self.transport, pos, ui)?;
        if let Some(object) = world.objects.get_mut(&id) {
            object.set_orientation_with_partition_owner(0.0, &mut world.partition_manager);
        }
        Some(id)
    }
}

/// The first carrier determines packaging and orders for the whole fleet.
struct ReinforcementTransport {
    id: ObjectId,
    template: Option<crate::game_logic::thing::SharedTemplate>,
    has_deliver_payload: bool,
    delivery: Option<DeliverPayloadAIUpdateModuleData>,
    exit: bool,
}

impl ReinforcementTransport {
    fn new(world: &GameLogic, id: ObjectId, exit: bool) -> Self {
        let primary = world.objects.get(&id);
        let template = primary.map(|object| object.thing().template.clone());
        let module =
            primary.filter(|object| object.authors_behavior_module("DeliverPayloadAIUpdate"));
        let delivery = module.and_then(|object| {
            object
                .get_template()
                .authored_module_data::<DeliverPayloadAIUpdateModuleData>("DeliverPayloadAIUpdate")
                .map(|data| (*data).clone())
        });
        Self {
            id,
            template,
            has_deliver_payload: module.is_some(),
            delivery,
            exit,
        }
    }

    fn matches(&self, object: &Object) -> bool {
        self.template
            .as_ref()
            .is_some_and(|template| object.get_template().is_equivalent_to(template))
    }
}

impl GameLogic {
    pub(in super::super) fn host_script_create_reinforcement_team_with_effects(
        &mut self,
        team_name: &str,
        waypoint_name: &str,
        interpreter: Option<&crate::game_logic::ScriptInterpreter>,
        ui: &mut ScriptPresentationEffects<'_>,
    ) {
        let Some(dest) = self.host_script_waypoint_position(waypoint_name) else {
            return;
        };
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
        let origin = if start.is_empty() {
            dest
        } else {
            self.host_script_waypoint_position(&start).unwrap_or(dest)
        };
        let need_to_move_to_destination = origin.x != dest.x || origin.z != dest.z;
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
        let team_is_current = |world: &Self| {
            lock_factory(&world.team_factory)
                .instances()
                .find_by_id(identity)
                .is_some_and(|current| std::sync::Arc::ptr_eq(&current, &team))
        };
        if !team_is_current(self) {
            return;
        }
        let Some(controller) = read_or_recover(&team).get_controlling_player_id() else {
            return;
        };

        let roster = ReinforcementTeam {
            name: team_name,
            identity,
            controller,
            transport: &transport,
            interpreter,
        };
        let fleet = roster
            .spawn_transport(self, origin, ui)
            .map(|id| ReinforcementTransport::new(self, id, transports_exit));
        self.spawn_reinforcement_rows(&roster, origin, units, ui);

        // Each stage can change the roster. Release its read lock before
        // invoking callbacks and take a fresh snapshot for the next stage.
        let members = || read_or_recover(&team).get_members().to_vec();
        if team_starts_full {
            self.fill_reinforcement_transports(members(), fleet.as_ref().map(|t| t.id), ui);
        }
        if let Some(transport) = &fleet {
            self.load_reinforcement_fleet(&roster, transport, members(), dest, ui);
        }

        // Validate that creation callbacks did not replace or destroy the
        // receiving team before issuing orders.  C++ activates a transported
        // reinforcement team only when its transport evacuates; a team with
        // no transport is activated here, immediately before the group move.
        if !team_is_current(self) {
            return;
        }

        let member_ids = members();
        if let Some(transport) = &fleet {
            self.dispatch_reinforcement_fleet(transport, member_ids, dest, ui);
        } else {
            write_or_recover(&team).set_active();
            if need_to_move_to_destination {
                self.dispatch_reinforcement_group(team_name, &member_ids, dest, ui);
            }
        }
    }

    fn spawn_reinforcement_rows(
        &mut self,
        team: &ReinforcementTeam<'_>,
        origin: glam::Vec3,
        units: Vec<(String, i32)>,
        ui: &mut ScriptPresentationEffects<'_>,
    ) {
        // C++ unit rows: X advances by 2.25 times the object's geometry
        // radius, Z samples terrain at the final X/Y, and each completed row
        // advances source-Y by two radii.  Host vectors are X/height/Z.
        let mut row_origin = origin;
        for (thing, count) in units {
            for index in 0..count {
                let Some(id) = team.spawn(self, &thing, row_origin, ui) else {
                    continue;
                };
                let Some(radius) = self
                    .objects
                    .get(&id)
                    .map(|object| object.geometry_info().major_radius)
                else {
                    continue;
                };
                let mut pos = row_origin;
                pos.x += 2.25 * index as f32 * radius;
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
                // A failed final spawn leaves the next row at this origin.
                if index + 1 == count {
                    row_origin.z += 2.0 * radius;
                }
            }
        }
    }

    /// TeamStartsFull preloads the team's own vehicles, excluding the scripted
    /// carrier. Unlike a Load All order, this inserts passengers immediately.
    fn fill_reinforcement_transports(
        &mut self,
        member_ids: Vec<u32>,
        primary_transport: Option<ObjectId>,
        ui: &mut ScriptPresentationEffects<'_>,
    ) {
        use game_engine::common::partition_solver::{
            BinPartitionSolver, EntriesVec, SolutionType, SpacesVec,
        };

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
        let mut partition = BinPartitionSolver::new(
            unit_entries,
            transport_spaces,
            SolutionType::PreferFastSolution,
        );
        partition.solve();
        for (unit, trans) in partition.get_solution() {
            self.reinforcement_add_to_contain_with_effects(ObjectId(*trans), ObjectId(*unit), ui);
        }
    }

    fn load_reinforcement_fleet(
        &mut self,
        team: &ReinforcementTeam<'_>,
        transport: &ReinforcementTransport,
        member_ids: Vec<u32>,
        dest: glam::Vec3,
        ui: &mut ScriptPresentationEffects<'_>,
    ) {
        let mut current_transport = transport.id;
        let put_in_container = transport
            .delivery
            .as_ref()
            .map(|data| data.put_in_container_name.as_str())
            .filter(|name| !name.is_empty());
        let mut transport_count = 1i32;

        for member in member_ids {
            let id = ObjectId(member);
            let Some(object) = self.host_object(id) else {
                continue;
            };
            if transport.matches(object)
                || object.transit.contained_by.is_some()
                || id == current_transport
            {
                continue;
            }
            let Some(carrier) = self
                .host_object(current_transport)
                .filter(|c| c.can_contain())
            else {
                continue;
            };
            // An incompatible rider is skipped. A compatible one can
            // require an additional transport, even for a single slot.
            let Some(slots) = self.transport_entry_slots(object, carrier) else {
                continue;
            };
            let mut pos = dest;
            pos.x += transport_count as f32 * carrier.geometry_info().major_radius;
            pos.y = self.raw_terrain_ground_height_at(pos);
            if !self.reinforcement_has_space(carrier, slots)
                && let Some(new_transport) = team.spawn_transport(self, pos, ui)
            {
                current_transport = new_transport;
                transport_count += 1;
            }

            let mut payload = id;
            if let Some(template) = put_in_container
                && let Some(container) = team.spawn(self, template, pos, ui)
                && self.parachute_can_contain(container, id)
            {
                match self.attach_parachute_rider_owned(container, id, ui) {
                    Ok(true) => payload = container,
                    Ok(false) => {}
                    Err(error) => log::error!("reinforcement PutInContainer failed: {error}"),
                }
            }
            self.reinforcement_add_to_contain_with_effects(current_transport, payload, ui);
        }
    }

    fn dispatch_reinforcement_group(
        &mut self,
        team_name: &str,
        members: &[u32],
        dest: glam::Vec3,
        ui: &mut ScriptPresentationEffects<'_>,
    ) {
        let group = self.create_team_ai_group(members);
        let ordered_members = self.ai_group_members(group);
        let mut executor =
            crate::command_executor::CommandExecutor::new_with_effects(self, 0, ui.reborrow());
        if let Err(error) = executor.execute_script_team_move(&ordered_members, dest) {
            log::error!("reinforcement team {team_name} move failed: {error}");
        }
    }

    fn dispatch_reinforcement_fleet(
        &mut self,
        transport: &ReinforcementTransport,
        members: Vec<u32>,
        dest: glam::Vec3,
        ui: &mut ScriptPresentationEffects<'_>,
    ) {
        for member in members {
            let id = ObjectId(member);
            let Some(object) = self.host_object(id) else {
                continue;
            };
            let carrier = transport.matches(object);
            if carrier && transport.has_deliver_payload {
                self.start_reinforcement_deliver_payload_with_effects(
                    id,
                    dest,
                    transport.delivery.as_ref(),
                    ui,
                );
                continue;
            }
            if (!carrier && object.status.disabled.held) || !object.has_ai_update_interface() {
                continue;
            }
            self.apply_unit_locomotor_set(id, "normal");
            if !carrier {
                self.unit_command_script_move_to(id, dest);
                continue;
            }
            let mut executor =
                crate::command_executor::CommandExecutor::new_with_effects(self, 0, ui.reborrow());
            if let Err(error) = executor.execute_move_to_and_evacuate_with_source(
                &[id],
                dest,
                transport.exit,
                crate::game_logic::host_command_button_hunt::HUNT_CMD_FROM_SCRIPT,
            ) {
                log::error!("reinforcement transport {id:?} evacuation failed: {error}");
            }
        }
    }

    /// Scripted riders use this exact transport, bypassing Enter redirection.
    fn reinforcement_has_space(&self, container: &Object, slots: usize) -> bool {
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
        effects: &mut ScriptPresentationEffects<'_>,
    ) -> bool {
        let (Some(container), Some(rider)) =
            (self.host_object(container_id), self.host_object(rider_id))
        else {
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
        self.set_owned_containment_with_track_effects(rider_id, container_id, enclosing, effects);
        let frame = self.timing.frame;
        self.set_owned_object_position_with_effects(rider_id, container_pos, frame, effects);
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
        data: Option<&DeliverPayloadAIUpdateModuleData>,
        effects: &mut ScriptPresentationEffects<'_>,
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
        let wing_physics = object.motion.locomotor.loco_appearance
            == crate::game_logic::LocomotorAppearance::Wings
            && object
                .motion
                .locomotor
                .selected_locomotor_definition
                .is_some()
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
            flight.reinforcement_drop_offset =
                glam::Vec3::new(data.drop_offset.x, data.drop_offset.z, data.drop_offset.y);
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
        let has_decal_texture =
            data.is_some_and(|data| !data.delivery_decal_template.texture_name.is_empty());
        if radius > 0.0 && has_decal_texture {
            self.create_delivery_radius_decal_with_effects(id, destination, radius, effects);
        }
    }
}
