//! Named ScriptActions operate synchronously on the driving Main world.
use super::*;
use generals_sim::scripting::world::ScriptNamedCommand;

#[derive(Clone, Copy)]
pub(super) enum ScriptFacingGoal {
    Object(ObjectId),
    Position(Vec3),
}

impl GameLogic {
    /// ScriptActions.cpp:6081–6177 clears the route, leaves the group and
    /// selects NORMAL before admitting either SCRIPT facing order.
    pub(super) fn apply_owned_script_face(&mut self, id: ObjectId, goal: ScriptFacingGoal) {
        if !self
            .host_object(id)
            .is_some_and(|unit| unit.has_ai_update_interface())
        {
            return;
        }
        self.clear_unit_movement_path(id);
        let Some(unit) = self.host_object_mut(id) else {
            return;
        };
        unit.clear_pending_waypoint_labels();
        unit.motion.navigation.requested_destination = None;
        unit.motion.navigation.waiting_for_path = false;
        unit.motion.navigation.pending_move = None;
        self.host_object_leave_group(id);
        self.apply_unit_locomotor_set(id, "normal");
        let Some(unit) = self.host_object_mut(id) else {
            return;
        };
        if !unit.is_mobile_for_ai_command() {
            return;
        }
        unit.orders.last_command_source =
            crate::game_logic::host_command_button_hunt::HUNT_CMD_FROM_SCRIPT;
        unit.motion.blocking.num_frames_blocked = 0;
        match goal {
            ScriptFacingGoal::Object(target) => self.private_face_object(id, target),
            ScriptFacingGoal::Position(position) => self.private_face_position(id, position),
        };
    }

    pub(crate) fn owned_named_script_object(
        &self,
        name: &str,
        this_object: Option<ObjectId>,
    ) -> Option<ObjectId> {
        // CPP ScriptEngine::getUnitNamed: exact authored name, or the calling
        // object (before condition object) supplied by the borrowed engine.
        if name == generals_sim::scripting::program::THIS_OBJECT {
            return this_object.filter(|id| self.host_object(*id).is_some());
        }
        self.host_object_id_by_script_name(name)
    }

    /// CPP ScriptActions.cpp1966 chooses NORMAL even if AI rejects the order;
    /// privateHunt.cpp3611 clears and reenters Hunt without leaving the group.
    pub(super) fn apply_owned_named_hunt(&mut self, name: &str, this_object: Option<ObjectId>) {
        let Some(id) = self.owned_named_script_object(name, this_object) else {
            return;
        };
        if !self
            .host_object(id)
            .is_some_and(|o| o.has_ai_update_interface())
        {
            return;
        }
        self.apply_unit_locomotor_set(id, "normal");
        if !self.owned_named_ai_command_admitted(id) {
            return;
        }

        self.drop_jet_targeters_on_attack_exit(id);
        self.clear_unit_movement_path(id);
        // The existing Rust stream is owned by this session. Initialize at
        // onEnter, rather than adopting an ambient stream on the next tick.
        let deadline = self.timing.frame.wrapping_add(self.timing.logic_random.next_u32() % 31);
        let frame = self.timing.frame;
        let Some((unit, audio_events)) = self.host_object_and_audio_events_mut(id) else {
            return;
        };
        Self::clear_owned_named_ai_goal(
            unit,
            frame,
            &mut crate::game_logic::ObjectAudio::queue(audio_events),
        );
        unit.orders.last_command_source =
            crate::game_logic::host_command_button_hunt::HUNT_CMD_FROM_SCRIPT;
        unit.set_auto_acquire_when_idle(true);
        unit.set_hunting(true);
        unit.set_ai_state(
            AIState::Patrolling,
            frame,
            &mut crate::game_logic::ObjectAudio::queue(audio_events),
        );
        unit.mark_jet_command_for_reload_interrupt(true);
        unit.set_status_moving(false);
        unit.unit_ai_runtime.set_hunt_scan_deadline(Some(deadline));
    }

    /// CPP AIUpdate.cpp2572/4014: SCRIPT admission uses the simulation
    /// controller and Object::isMobile, independently of display locality.
    fn owned_named_ai_command_admitted(&self, id: ObjectId) -> bool {
        let Some(unit) = self.host_object(id) else {
            return false;
        };
        let sleeping_ai = unit.ai_attitude()
            == crate::game_logic::host_strategy_center::HostAiAttitude::Sleep
            && unit
                .owner_player_id
                .and_then(|pid| self.roster.players.get(&pid))
                .is_none_or(|p| !p.is_human);
        unit.is_alive()
            && !unit.status.effectively_dead
            && !sleeping_ai
            && !unit.refuses_ai_orders()
            && unit.is_mobile_for_ai_command()
            && !unit.is_kind_of(KindOf::Projectile)
    }

    /// The bounded onExit phase shared by commands that clear the current
    /// AI machine. It borrows only the canonical object, with no registry lookup.
    pub(super) fn clear_owned_named_ai_goal(
        unit: &mut Object,
        frame: u32,
        audio: &mut crate::game_logic::ObjectAudio<'_>,
    ) {
        if unit.is_hunting() || matches!(unit.ai_state(), AIState::Patrolling) {
            unit.release_weapon_lock(WeaponLockType::LockedTemporarily);
        }
        // Deleting the parent also exits its active attack submachine
        // (CPP AIAttackState::onExit5668), including Hunt -> Hunt reentry.
        if matches!(
            unit.ai_state(),
            AIState::Attacking
                | AIState::AttackingGround
                | AIState::AttackMoving
                | AIState::GuardRetaliating
        ) {
            unit.set_status_attacking(false);
            unit.set_status_firing_weapon(false);
            unit.set_status_aiming_weapon(false);
            unit.set_status_ignoring_stealth(false);
            unit.model_condition_bits &=
                !(1u128 << crate::game_logic::host_enum_table_residual::MC_BIT_ATTACKING);
            unit.clear_leech_range_mode_for_all_weapons();
            unit.set_turret_target_object(None, false);
        }
        unit.clear_pending_waypoint_labels();
        unit.motion.navigation.requested_destination = None;
        unit.motion.navigation.waiting_for_path = false;
        unit.motion.navigation.pending_move = None;
        unit.clear_target(audio);
        unit.set_target_location(None, frame, audio);
        unit.set_force_attack(false);
        unit.set_guard_position(None, frame, audio);
        unit.set_guard_target(None, frame, audio);
        unit.end_guard_retaliate(audio);
    }

    /// SCRIPT groupIdle keeps group/locomotor preparation intact. Ordinary
    /// player Stop has additional effects and cannot stand in for this command.
    pub(super) fn apply_owned_script_idle(&mut self, id: ObjectId) {
        self.apply_owned_idle(
            id,
            crate::game_logic::host_command_button_hunt::HUNT_CMD_FROM_SCRIPT,
        );
    }

    /// The same privateIdle transition with an explicit original command source.
    pub(in crate::game_logic) fn apply_owned_idle(&mut self, id: ObjectId, source: u32) {
        self.apply_owned_idle_member(id, source, &mut std::collections::HashSet::new());
    }

    fn apply_owned_idle_member(
        &mut self,
        id: ObjectId,
        source: u32,
        visited: &mut std::collections::HashSet<ObjectId>,
    ) {
        // Malformed/stale containment links cannot reenter an already visited
        // object. Effects remain depth first at the original synchronous point.
        if !visited.insert(id) {
            return;
        }
        let Some(unit) = self.host_object(id) else {
            return;
        };
        if !unit.has_ai_update_interface() || unit.refuses_ai_orders() {
            return;
        }
        let occupants = if unit.thing().template.transport.contain_module.kind != ContainModuleKind::None {
            unit.contained_units()
        } else {
            Vec::new()
        };
        // CPP2572 general command admission and3067 privateIdle: Idle
        // accepts immobile AI. The mobile check belongs to Guard/Hunt.
        let sleeping_ai = unit.ai_attitude()
            == crate::game_logic::host_strategy_center::HostAiAttitude::Sleep
            && unit
                .owner_player_id
                .and_then(|pid| self.roster.players.get(&pid))
                .is_none_or(|player| !player.is_human);
        if !unit.is_alive()
            || unit.status.effectively_dead
            || sleeping_ai
            || unit.is_kind_of(KindOf::Projectile)
            || unit.orders.is_surrendered
        {
            return;
        }
        self.drop_jet_targeters_on_attack_exit(id);
        self.clear_unit_movement_path(id);
        let frame = self.timing.frame;
        let Some((unit, audio_events)) = self.host_object_and_audio_events_mut(id) else {
            return;
        };
        Self::clear_owned_named_ai_goal(
            unit,
            frame,
            &mut crate::game_logic::ObjectAudio::queue(audio_events),
        );
        unit.stop(&mut crate::game_logic::ObjectAudio::queue(audio_events));
        unit.clear_guard_chase();
        unit.unit_ai_runtime.clear_guard();
        unit.unit_ai_runtime.clear_hunt();
        unit.set_hunting(false);
        unit.set_ai_state(
            AIState::Idle,
            frame,
            &mut crate::game_logic::ObjectAudio::queue(audio_events),
        );
        unit.orders.last_command_source = source;
        unit.mark_jet_command_for_reload_interrupt(true);
        // CPP privateIdle3094 and AIGroup2069 also idle garrisoned AI.
        for occupant in occupants {
            if occupant != id {
                self.apply_owned_idle_member(occupant, source, visited);
            }
        }
    }

    /// CPP ScriptActions.cpp1861: leaveGroup, capture position, NORMAL,
    /// then SCRIPT GuardPosition. Even a rejected order keeps the first effects.
    pub(super) fn apply_owned_named_guard(&mut self, name: &str, this_object: Option<ObjectId>) {
        let Some(id) = self.owned_named_script_object(name, this_object) else {
            return;
        };
        let Some(unit) = self.host_object_mut(id) else {
            return;
        };
        if !unit.has_ai_update_interface() {
            return;
        }
        self.host_object_leave_group(id);
        let Some(position) = self.host_object(id).map(|unit| unit.get_position()) else {
            return;
        };
        self.apply_unit_locomotor_set(id, "normal");
        self.apply_owned_script_guard_position(id, position);
    }

    /// Shared private Guard entry, after each action's distinct preparation.
    /// TeamGuard does not leave its group or select a new locomotor set.
    pub(crate) fn apply_owned_script_guard_position(&mut self, id: ObjectId, position: Vec3) {
        self.apply_owned_script_guard(id, position, None);
    }

    pub(super) fn apply_owned_script_guard_area(
        &mut self,
        id: ObjectId,
        position: Vec3,
        area: &str,
    ) {
        self.apply_owned_script_guard(id, position, Some(area));
    }

    fn apply_owned_script_guard(&mut self, id: ObjectId, position: Vec3, area: Option<&str>) {
        if !self
            .host_object(id)
            .is_some_and(|unit| unit.has_ai_update_interface())
            || !self.owned_named_ai_command_admitted(id)
        {
            return;
        }
        // aiDoCommand clears GuardRetaliate before privateGuard stages a new
        // target; ordinary guard replacement stages before its own clear.
        if self
            .host_object(id)
            .is_some_and(|unit| unit.ai_state() == AIState::GuardRetaliating)
            && !matches!(
                self.clear_base_ai_machine_owned(id, &mut Default::default()),
                Ok(true)
            )
        {
            return;
        }
        {
            // Both privateGuardPosition and privateGuardArea install their
            // new guard data before the old state machine exits.
            let Some(unit) = self.host_object_mut(id) else {
                return;
            };
            unit.unit_ai_runtime
                .stage_guard_target_type(if area.is_some() {
                    crate::game_logic::object::GuardTargetType::Area
                } else {
                    crate::game_logic::object::GuardTargetType::Location
                });
            unit.unit_ai_runtime.set_raw_guard_position(Some(position));
            unit.set_guard_mode(GuardMode::Normal);
            if let Some(area) = area {
                unit.unit_ai_runtime.set_raw_guard_target(None);
                unit.unit_ai_runtime
                    .set_raw_guard_area(Some(area.to_owned()));
            }
        }
        let clear_team_target = self.host_object(id).is_some_and(|unit| {
            matches!(
                unit.guard_chase_phase(),
                GuardChasePhase::Inner | GuardChasePhase::Aggressor
            )
        });
        // The new guard data is already staged above. Run the outgoing
        // machine's callbacks before clearing its paths and projections.
        if !matches!(
            self.clear_base_ai_machine_owned(id, &mut Default::default()),
            Ok(true)
        ) {
            return;
        }
        self.drop_jet_targeters_on_attack_exit(id);
        if clear_team_target {
            self.set_host_team_common_target(id, None);
        }
        self.clear_unit_movement_path(id);
        let frame = self.timing.frame;
        let Some((unit, audio_events)) = self.host_object_and_audio_events_mut(id) else {
            return;
        };
        Self::clear_owned_named_ai_goal(
            unit,
            frame,
            &mut crate::game_logic::ObjectAudio::queue(audio_events),
        );
        unit.clear_guard_chase();
        unit.unit_ai_runtime.clear_guard();
        unit.unit_ai_runtime.clear_hunt();
        unit.set_hunting(false);
        unit.set_guard_mode(GuardMode::Normal);
        unit.orders.last_command_source =
            crate::game_logic::host_command_button_hunt::HUNT_CMD_FROM_SCRIPT;
        if let Some(area) = area {
            // privateGuardArea installs both its polygon and center before
            // entering AI_GUARD; state entry must observe the area target.
            unit.set_guard_area_trigger(Some(area.to_owned()));
            unit.set_ai_state(
                AIState::GuardingArea,
                frame,
                &mut crate::game_logic::ObjectAudio::queue(audio_events),
            );
        } else {
            unit.set_guard_position(
                Some(position),
                frame,
                &mut crate::game_logic::ObjectAudio::queue(audio_events),
            );
        }
        unit.mark_jet_command_for_reload_interrupt(true);
        self.return_guard_to_post(id);
    }

    /// CPP privateEvacuate(FALSE) orders AI_EXIT in contained-list order;
    /// onEnter notifies the container synchronously, while its update waits
    /// for landing and doors before removing the passenger.
    pub(super) fn order_owned_script_passengers_to_exit(
        &mut self,
        container_id: ObjectId,
        reject_subdued: bool,
    ) {
        self.order_owned_passengers_to_exit_with_effects(
            container_id,
            reject_subdued,
            crate::game_logic::host_command_button_hunt::HUNT_CMD_FROM_SCRIPT,
            &mut Default::default(),
        );
    }

    /// ChinookAIUpdate defers inherited privateEvacuate until the landing
    /// state completes. Ground transports can order their passengers now.
    pub(in crate::game_logic) fn apply_owned_script_evacuate(
        &mut self,
        id: ObjectId,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        use generals_sim::chinook::ChinookFlightEntry;

        let entry = self.host_object_mut(id).and_then(|object| {
            let pos = object.get_position();
            let ai = object.aircraft.chinook_ai.as_mut()?;
            ai.pos = [pos.x, pos.z, pos.y];
            ai.queue_script_evacuate()
        });
        if let Some(entry) = entry {
            if entry == ChinookFlightEntry::Landing {
                // ChinookAIUpdate::setMyState clears the previous flight order.
                self.drop_jet_targeters_on_attack_exit(id);
                let frame = self.timing.frame;
                if let Some((object, events)) = self.host_object_and_audio_events_mut(id) {
                    let mut audio = crate::game_logic::ObjectAudio::queue(events);
                    Self::clear_owned_named_ai_goal(object, frame, &mut audio);
                    object.stop(&mut audio);
                    object.set_ai_state(AIState::Idle, frame, &mut audio);
                    object.unit_ai_runtime.update_transport_movement(|movement| {
                        movement.pending_evacuate = false;
                    });
                }
            }
            return self.apply_chinook_flight_entry(id, entry, effects);
        }
        self.order_owned_passengers_to_exit_with_effects(
            id,
            true,
            crate::game_logic::host_command_button_hunt::HUNT_CMD_FROM_SCRIPT,
            effects,
        );
        Ok(())
    }

    /// OpenContain::orderAllPassengersToExit against the actual receiving roster.
    /// The command only enters each passenger's AI_EXIT state; removal happens
    /// later in `update_owned_passenger_exit` after the container permits it.
    pub(crate) fn order_owned_passengers_to_exit_with_effects(
        &mut self,
        container_id: ObjectId,
        reject_subdued: bool,
        source: u32,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> bool {
        let Some(container) = self.host_object(container_id) else {
            return false;
        };
        let passengers = if container.is_cave_style_container() {
            self.economy.infrastructure.cave_system.contained_for_index(container.transit.passengers.cave_index)
        } else if container.is_tunnel_network_style_container() {
            let mut passengers = self.tunnel_network_contained_for_player(container.tunnel_system_key());
            for &passenger in container.contained_unit_ids() {
                if !passengers.contains(&passenger) {
                    passengers.push(passenger);
                }
            }
            passengers
        } else {
            container.contained_units()
        };
        let mut any = false;
        for passenger in passengers {
            any |= self.order_owned_passenger_to_exit_with_effects(
                passenger,
                container_id,
                reject_subdued,
                source,
                effects,
            );
        }
        any
    }

    /// C++ `AIUpdateInterface::privateExit` / one iteration of
    /// `OpenContain::orderAllPassengersToExit`: clear the passenger machine,
    /// target the container, and enter AI_EXIT while the rider stays contained.
    pub(crate) fn order_owned_passenger_to_exit_with_effects(
        &mut self,
        passenger: ObjectId,
        container_id: ObjectId,
        reject_subdued: bool,
        source: u32,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> bool {
        let Some(container) = self.host_object(container_id) else {
            return false;
        };
        if reject_subdued && container.is_subdued_disabled() {
            return false;
        }
        let cave_index = container.is_cave_style_container().then_some(container.transit.passengers.cave_index);
        let tunnel_member = container.is_tunnel_network_style_container()
            && self
                .tunnel_network_registry()
                .player_holding_unit(passenger)
                .is_some();
        if passenger == container_id
            || !self.host_object(passenger).is_some_and(|p| {
                p.has_ai_update_interface()
                    && p.is_alive()
                    && !p.status.effectively_dead
                    && if let Some(index) = cave_index {
                        self.economy.infrastructure.cave_system.is_in_network(index, passenger)
                    } else if tunnel_member {
                        true
                    } else {
                        p.transit.contained_by == Some(container_id)
                    }
            })
        {
            return false;
        }
        self.drop_jet_targeters_on_attack_exit(passenger);
        self.clear_unit_movement_path(passenger);
        self.stop_hacker_internet_hack(passenger);
        let operation_frame = self.timing.frame;
        let Some((object, attack_events, audio_events, partition)) =
            self.host_object_attack_audio_partition_mut(passenger)
        else {
            return false;
        };
        Self::clear_owned_named_ai_goal(
            object,
            operation_frame,
            &mut crate::game_logic::ObjectAudio::queue(audio_events),
        );
        object.set_target_with_operation(
            Some(container_id),
            attack_events,
            &mut crate::game_logic::ObjectAudio::queue(audio_events),
            operation_frame,
            &mut effects.reborrow_for_object(partition),
        );
        object.orders.last_command_source = source;
        object.set_ai_state(
            AIState::Exiting,
            operation_frame,
            &mut crate::game_logic::ObjectAudio::queue(audio_events),
        );
        // ChinookAIUpdate::onObjectWantsToEnterOrExit makes idle flight
        // seek a landing place. No passenger is removed by this command.
        if let Some(ai) = self
            .host_object_mut(container_id)
            .and_then(|c| c.aircraft.chinook_ai.as_mut())
        {
            ai.wanting_enter_or_exit = true;
        }
        true
    }

    #[cfg(test)]
    /// CPP AIExitState::update. The goal and passenger are resolved from this
    /// instance each time, so deletion/replacement cannot select another world.
    pub(crate) fn update_owned_passenger_exit(&mut self, passenger: ObjectId) -> generals_sim::GameLogicResult<()> {
        self.update_owned_passenger_exit_with_effects(passenger, &mut Default::default())
    }
    pub(crate) fn update_owned_passenger_exit_with_effects(
        &mut self,
        passenger: ObjectId,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        let Some(object) = self.host_object(passenger) else {
            return Ok(());
        };
        let Some(container_id) = object.targeting.target.filter(|id| *id != passenger) else {
            self.apply_owned_script_idle(passenger);
            return Ok(());
        };
        let can_rappel = object.is_kind_of(KindOf::Infantry);
        let Some(container) = self.host_object(container_id) else {
            self.apply_owned_script_idle(passenger);
            return Ok(());
        };
        // A malformed or stale restored relationship must not eject a rider
        // from a different container or manufacture a passenger at this one.
        // TunnelContain's roster is the shared player network; the AI_EXIT
        // goal is the exit mouth selected for this passenger. A ReallyDamaged
        // garrison no longer accepts entry, but that entry rule must not trap
        // occupants already inside: AI_EXIT validates roster membership only.
        let valid_membership = if container.is_cave_style_container() {
            self.economy.infrastructure.cave_system.is_in_network(container.transit.passengers.cave_index, passenger)
        } else if container.is_tunnel_network_style_container() {
            self.tunnel_network_registry()
                .player_holding_unit(passenger)
                .is_some()
        } else {
            object.transit.contained_by == Some(container_id)
                && container.contained_unit_ids().contains(&passenger)
        };
        if !valid_membership {
            self.apply_owned_script_idle(passenger);
            return Ok(());
        }
        let rail_contain = container.thing().template.transport.contain_module.kind
            == crate::game_logic::ContainModuleKind::RailedTransport;
        if rail_contain && self.railed_dock_config(container_id).is_some()
            && !self.railed_dock_reserve_exit(container_id)
        {
            return Ok(());
        }
        let transport_contain = container.uses_transport_contain_exit_busy();
        if container.is_subdued_disabled()
            || (transport_contain && container.is_transport_exit_busy(self.timing.frame))
            || container.aircraft.chinook_ai.as_ref().is_some_and(|ai| {
                ai.ai_free_to_exit(can_rappel)
                    == generals_sim::chinook::ChinookFreeToExit::WaitToExit
            })
        {
            return Ok(());
        }
        // TransportContain::reserveDoorForExit returns DOOR_NONE_AVAILABLE
        // when this rider cannot legally stand at the hull. AIExitState treats
        // that as failure and leaves the passenger contained; it is not a wait.
        if transport_contain
            && !crate::game_logic::world_objects::is_specific_rider_free_to_exit(
                container,
                object,
                &self.pathfinding_system.grid,
            )
        {
            self.apply_owned_script_idle(passenger);
            return Ok(());
        }
        let exited = if container.is_garrison_contain() {
            self.remove_owned_occupant_with_bonus_callback(container_id, passenger, effects);
            self.garrison_exit_occupant_via_door_with_effects(passenger, container_id, effects)?
        } else {
            self.unit_command_exit_via_open_contain_with_effects(passenger, container_id, effects)
        };
        if exited {
            self.record_passenger_exit(container_id);
        }
        if self
            .host_object(passenger)
            .is_some_and(|p| p.ai_state() == AIState::Exiting)
        {
            self.apply_owned_script_idle(passenger);
        }
        Ok(())
    }
    /// Preserve the command-time channels after the asynchronous
    /// AI_EXIT state performs the physical removal. Tunnel/cave exits record
    /// themselves inside their network owner operations.
    fn record_passenger_exit(&mut self, container_id: ObjectId) {
        let Some(container) = self.host_object(container_id) else {
            return;
        };
        if container.is_tunnel_network_style_container() || container.is_cave_style_container() {
            return;
        }
        if container.is_garrison_contain() {
            self.record_garrison_exit();
            return;
        }
        let is_overlord = container.is_overlord_style_container()
            || container.transit.contained_by.is_some_and(|outer| {
                self.host_object(outer).is_some_and(|hull| {
                    hull.is_overlord_style_container()
                        && hull.transit.passengers.overlord_portable_occupant == Some(container_id)
                        && self.redirected_containment_owner(outer) == container_id
                })
            });
        if is_overlord {
            self.record_overlord_bunker_exit();
        } else if container.is_battle_bus_style_container() {
            self.record_battle_bus_unload();
        } else if container.is_technical_style_container() {
        } else if container.is_combat_chinook_style_container() {
            self.record_combat_chinook_unload();
        } else if container.is_listening_outpost_style_container() {
            self.record_listening_outpost_unload();
        } else if container.is_troop_crawler_style_container() {
            self.record_troop_crawler_unload();
        } else if container.can_contain() {
            self.record_transport_unload();
        }
    }

    pub(super) fn apply_owned_named_script_command(
        &mut self,
        request: ScriptNamedCommand<'_>,
        this_object: Option<ObjectId>,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        match request {
            ScriptNamedCommand::Stop { unit } => {
                if let Some(id) = self.owned_named_script_object(unit, this_object) {
                    // CPP4519 Idle alone: retain group and current locomotor.
                    self.apply_owned_script_idle(id);
                }
                return Ok(());
            }
            ScriptNamedCommand::Hunt { unit } => {
                self.apply_owned_named_hunt(unit, this_object);
                return Ok(());
            }
            ScriptNamedCommand::Guard { unit } => {
                self.apply_owned_named_guard(unit, this_object);
                return Ok(());
            }
            ScriptNamedCommand::Enter { unit, target } => {
                let Some(id) = self.owned_named_script_object(unit, this_object) else {
                    return Ok(());
                };
                let Some(target) = self.owned_named_script_object(target, this_object) else {
                    return Ok(());
                };
                let Some(position) = self.host_object(target).map(|object| object.get_position())
                else {
                    return Ok(());
                };
                if !self
                    .host_object(id)
                    .is_some_and(|object| object.has_ai_update_interface())
                {
                    return Ok(());
                }
                // CPP ScriptActions1499: leaveGroup and NORMAL precede aiEnter.
                self.host_object_leave_group(id);
                self.apply_unit_locomotor_set(id, "normal");
                if !self.owned_named_ai_command_admitted(id)
                    || !self.can_unit_enter_script_target(id, target)
                {
                    return Ok(());
                }
                let Some(object) = self.host_object_mut(id) else {
                    return Ok(());
                };
                object.orders.last_command_source =
                    crate::game_logic::host_command_button_hunt::HUNT_CMD_FROM_SCRIPT;
                self.unit_command_stop_moving_order_target(id, Some(target))?;
                if !self.unit_command_path_with_state_ignoring(
                    id,
                    position,
                    AIState::Entering,
                    Some(target),
                )? {
                    // Preserve the existing Enter state's obstacle continuation
                    // when no ordinary path reaches the contained destination.
                    let frame = self.timing.frame;
                    if let Some((object, audio_events)) = self.host_object_and_audio_events_mut(id)
                    {
                        object.motion.blocking.ignored_obstacle_id = Some(target);
                        object.set_ai_state(
                            AIState::Entering,
                            frame,
                            &mut crate::game_logic::ObjectAudio::queue(audio_events),
                        );
                    }
                }
                return Ok(());
            }
            ScriptNamedCommand::Evacuate { unit } => {
                let Some(id) = self.owned_named_script_object(unit, this_object) else {
                    return Ok(());
                };
                if !self
                    .host_object(id)
                    .is_some_and(|object| object.has_ai_update_interface())
                {
                    return Ok(());
                }
                // CPP ScriptActions1544: leaveGroup, NORMAL, aiEvacuate(FALSE).
                self.host_object_leave_group(id);
                self.apply_unit_locomotor_set(id, "normal");
                return self.apply_owned_script_evacuate(id, effects);
            }
            _ => {}
        }
        let (unit, target) = match request {
            ScriptNamedCommand::ForceAttack { unit, target }
            | ScriptNamedCommand::FaceObject { unit, target } => (unit, target),
            ScriptNamedCommand::Hunt { .. }
            | ScriptNamedCommand::Stop { .. }
            | ScriptNamedCommand::Guard { .. }
            | ScriptNamedCommand::Enter { .. }
            | ScriptNamedCommand::Evacuate { .. } => {
                unreachable!("single-unit command handled above")
            }
        };
        let Some(id) = self.owned_named_script_object(unit, this_object) else {
            return Ok(());
        };
        let Some(target_id) = self.owned_named_script_object(target, this_object) else {
            return Ok(());
        };
        if matches!(request, ScriptNamedCommand::FaceObject { .. }) {
            self.apply_owned_script_face(id, ScriptFacingGoal::Object(target_id));
            return Ok(());
        }
        if !self
            .host_object(id)
            .is_some_and(|o| o.has_ai_update_interface())
        {
            return Ok(());
        }
        // ScriptActions.cpp:1042: leaveGroup precedes NORMAL selection.
        self.host_object_leave_group(id);
        self.apply_unit_locomotor_set(id, "normal");
        match request {
            ScriptNamedCommand::Hunt { .. }
            | ScriptNamedCommand::Stop { .. }
            | ScriptNamedCommand::Guard { .. }
            | ScriptNamedCommand::Enter { .. }
            | ScriptNamedCommand::Evacuate { .. }
            | ScriptNamedCommand::FaceObject { .. } => {
                unreachable!("non-attack command handled above")
            }
            ScriptNamedCommand::ForceAttack { .. } => {
                // ScriptActions::doNamedAttack reaches aiForceAttackObject directly.
                // Like SpawnBehavior::orderSlavesToAttackTarget, that AI command
                // enters the force-attack state without the command-translator's
                // WeaponSet eligibility preflight (AIUpdate.cpp:3421-3438).
                self.unit_command_direct_force_attack_with_effects(
                    id,
                    target_id,
                    -1,
                    crate::game_logic::host_command_button_hunt::HUNT_CMD_FROM_SCRIPT,
                    effects,
                )?;
            }
        }
        Ok(())
    }
}
