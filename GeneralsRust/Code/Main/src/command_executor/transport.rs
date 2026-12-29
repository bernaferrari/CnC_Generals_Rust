//! Enter, exit, evacuate, dock, combat drop, railed transport.
#![allow(unused_imports, unused_variables, dead_code, non_snake_case)]
use super::*;
use crate::command_system::{
    CommandResult, CommandType, DropTarget, GameCommand, GuardTarget, PowerTarget,
    SpecialPowerType, WeaponSlot, WeaponTarget,
};
use crate::game_logic::game_logic::AudioEventRequest;
use crate::game_logic::{
    AIState, GameLogic, KindOf, ObjectId, ObjectType, PendingSpecialAbility, Resources, Team,
    radar_notifications::RadarKind,
};
use crate::localization;
use crate::ui::audio::translate_audio_event;
use game_engine::common::ascii_string::AsciiString;
use glam::Vec3 as LogicCoord3D;
use glam::Vec3;
use log::{debug, warn};
use std::collections::{HashMap, HashSet};

impl<'a> CommandExecutor<'a> {
    /// C++ `AIGroup::groupExecuteRailedTransport` →
    /// `RailedTransportAIUpdate::privateExecuteRailedTransport`.
    pub(crate) fn execute_railed_transport(&mut self, units: &[ObjectId]) -> CommandResult {
        let mut any = false;
        for &unit_id in units {
            if self.game_logic.execute_railed_transport_for(unit_id) {
                any = true;
            }
        }
        if any {
            CommandResult::Success
        } else {
            CommandResult::InvalidCommand
        }
    }

    /// Find the nearest building that can accept this unit for garrison/enter.
    pub(super) fn find_nearest_garrison_target(&self, unit_id: ObjectId) -> Option<ObjectId> {
        let unit = self.game_logic.host_object(unit_id)?;
        let unit_pos = unit.get_position();
        let unit_team = unit.team;
        // Pure residual acquire: nearest friendly container with capacity (3D).
        let candidates: Vec<_> = self
            .game_logic
            .host_objects()
            .registered()
            .filter_map(|(&obj_id, obj)| {
                if obj.team != unit_team || !obj.is_alive() || !obj.can_contain() {
                    return None;
                }
                // This helper feeds the normal garrison/Enter acquire path,
                // not an internal payload spawn.  Keep its candidate screen
                // on the centralized ContainModule authority so a heavy
                // rider cannot be matched to a transport with only one raw
                // body slot left.
                if !self
                    .game_logic
                    .can_unit_enter_normal_target(unit_id, obj_id)
                {
                    return None;
                }
                Some(
                    generals_sim::target_acquisition::AcquisitionCandidate {
                        id: obj_id,
                        team: obj.team,
                        position: obj.get_position(),
                        is_alive: true,
                        is_neutral: false,
                        under_construction: obj.status.under_construction,
                        combat_kind: true,
                        effectively_stealthed: false,
                        is_air: false,
                        eject_invulnerable: false,
                    },
                )
            })
            .collect();
        generals_sim::target_acquisition::pick_nearest_target(
            unit_id,
            unit_team,
            unit_pos,
            candidates,
            |_| f32::MAX,
            |_| true,
        )
        .map(|(id, _, _)| id)
    }

    // === Transport Commands ===

    /// Issue the physical C++ `AI_ENTER` order after the caller has applied
    /// the command-specific admission gate.  Returns false only when the
    /// order/path authority itself refuses the transition.
    pub(super) fn issue_enter_order(
        &mut self,
        unit_id: ObjectId,
        target_id: ObjectId,
        target_pos: Vec3,
        target_radius: f32,
    ) -> generals_sim::GameLogicResult<bool> {
        let unit_in_tunnel = self
            .game_logic
            .tunnel_network_registry()
            .player_holding_unit(unit_id)
            .is_some();
        let previous_container = self.game_logic.host_object(unit_id).and_then(|unit| {
            if matches!(unit.ai_state(), AIState::Docked | AIState::Garrisoned)
                || unit_in_tunnel
            {
                unit.container_id().or(unit.targeting.target)
            } else {
                None
            }
        });
        if let Some(previous_container) = previous_container {
            if previous_container != target_id {
                // C++ OpenContain::addToContain refuses a rider that is
                // already contained. Transfer is Exit then a new Enter.
                return Ok(false);
            }
        }

        // Stop-moving + order-target via GameLogic authority API.
        self.game_logic
            .unit_command_stop_moving_order_target(unit_id, Some(target_id))?;
        // C++ AIEnterState enters immediately when the unit is already
        // close enough to the goal container — the same
        // `selection_radius + container_radius + 4.0` authority the
        // Entering tick uses for doEnter (support update enter_range).
        // An at-goal unit must not fail the order only because no A*
        // allocation is needed.
        let in_enter_range = self
            .game_logic
            .host_object(unit_id)
            .is_some_and(|unit| {
                unit.get_position().distance(target_pos)
                    <= unit.display.selection_radius + target_radius + 4.0
            });
        if in_enter_range {
            self.game_logic
                .unit_command_set_ai_state(unit_id, AIState::Entering)
        } else {
            self.path_to_goal_with_state_ignoring(
                unit_id,
                target_pos,
                AIState::Entering,
                Some(target_id),
            )
        }
    }

    pub(super) fn execute_enter(
        &mut self,
        units: &[ObjectId],
        target_id: ObjectId,
    ) -> generals_sim::GameLogicResult<CommandResult> {
        // C++ JetAIUpdate::privateEnter → doLandingCommand.
        let jet_landed = units.iter().copied().any(|unit_id| {
            self.game_logic
                .try_jet_enter_or_repair_airfield_with_effects(unit_id, target_id, &mut self.ui)
        });
        if jet_landed {
            return Ok(CommandResult::Success);
        }

        let (target_pos, target_radius, is_container) = match self.game_logic.host_object(target_id) {
            Some(target) if target.is_alive() && !target.status.under_construction => {
                (target.get_position(), target.display.selection_radius, target.can_contain())
            }
            _ => return Ok(CommandResult::InvalidTarget),
        };

        let mut admitted = false;
        let mut issued = false;
        for &unit_id in units {
            if !self.can_issue_enter(unit_id, target_id) {
                continue;
            }
            admitted = true;

            if self.issue_enter_order(unit_id, target_id, target_pos, target_radius)? {
                issued = true;
            }
        }
        Ok(if issued {
            let (heal, structure, enemies, allies) = match (
                units
                    .first()
                    .and_then(|id| self.game_logic.host_object(*id)),
                self.game_logic.host_object(target_id),
            ) {
                (Some(unit), Some(target)) => {
                    let rel = match (unit.owner_player_id, target.owner_player_id) {
                        (Some(a), Some(b)) => self.game_logic.player_relationship(a, b),
                        _ if unit.team == target.team => game_engine::common::game_common::Relationship::Allies,
                        _ => game_engine::common::game_common::Relationship::Neutral,
                    };
                    (
                        target.is_kind_of(crate::game_logic::KindOf::HealPad),
                        target.is_kind_of(crate::game_logic::KindOf::Structure),
                        rel == game_engine::common::game_common::Relationship::Enemies,
                        rel == game_engine::common::game_common::Relationship::Allies,
                    )
                }
                _ => (false, false, false, true),
            };
            let slot = crate::game_logic::audio_dispatch_impl::enter_voice_slot(
                heal, structure, enemies, allies,
            );
            self.game_logic.queue_picked_unit_voice(units, slot);
            CommandResult::Success
        } else if !admitted && !is_container {
            CommandResult::InvalidTarget
        } else {
            CommandResult::InvalidCommand
        })
    }

    /// C++ MSG_EXIT occupant: the unit is inside a container / tunnel.
    fn unit_is_exit_occupant(&self, id: ObjectId) -> bool {
        let Some(obj) = self.game_logic.host_object(id) else {
            return false;
        };
        let is_contained = matches!(
            obj.ai_state(),
            AIState::Docked | AIState::Garrisoned | AIState::Entering | AIState::Docking
        );
        let in_tunnel = self
            .game_logic
            .tunnel_network_registry()
            .player_holding_unit(id)
            .is_some();
        let in_cave = self
            .game_logic
            .cave_networks()
            .index_holding_unit(id)
            .is_some();
        is_contained
            || in_tunnel
            || in_cave
            || obj.container_id().is_some()
            || obj.transit.contained_by.is_some()
    }

    pub(super) fn execute_exit(&mut self, units: &[ObjectId]) -> generals_sim::GameLogicResult<CommandResult> {
        // C++ MSG_EXIT selects occupants when any are present; otherwise the
        // container's privateEvacuate orders its whole roster.  In both cases
        // privateExit/orderAllPassengersToExit enters AI_EXIT.  No passenger is
        // unlinked in this command handler.
        let occupant_selected = units.iter().any(|&id| self.unit_is_exit_occupant(id));
        let mut seen_units: HashSet<ObjectId> = HashSet::new();
        let mut marked_containers: HashSet<ObjectId> = HashSet::new();
        let mut ordered = false;

        for &selected_id in units {
            let Some(selected_obj) = self.game_logic.host_object(selected_id) else {
                continue;
            };

            // OverlordContain redirects the contain interface itself. Keep the
            // outer selection gates, then order the actual child roster.
            let selected_id = if selected_obj.can_contain() {
                if selected_obj.is_subdued_disabled() || !selected_obj.is_alive() {
                    continue;
                }
                self.game_logic.redirected_containment_owner(selected_id)
            } else {
                selected_id
            };
            let Some(selected_obj) = self.game_logic.host_object(selected_id) else {
                continue;
            };

            if selected_obj.can_contain() {
                if occupant_selected || selected_obj.is_subdued_disabled() {
                    continue;
                }
                let passengers = if selected_obj.is_tunnel_network_style_container() {
                    let player_id = selected_obj.tunnel_system_key();
                    let mut passengers = self
                        .game_logic
                        .tunnel_network_contained_for_player(player_id);
                    for contained in selected_obj.contained_units() {
                        if !passengers.contains(&contained) {
                            passengers.push(contained);
                        }
                    }
                    passengers
                } else if selected_obj.is_cave_style_container() {
                    self.game_logic
                        .cave_networks()
                        .contained_for_index(selected_obj.transit.passengers.cave_index)
                } else {
                    selected_obj.contained_units()
                };
                if passengers.is_empty() {
                    continue;
                }
                // privateEvacuate exposes stealth-garrison passengers before
                // issuing the non-instant exit orders.
                if marked_containers.insert(selected_id) {
                    self.game_logic.mark_all_passengers_detected(selected_id);
                }
                for passenger in passengers {
                    if seen_units.insert(passenger)
                        && self.game_logic.order_owned_passenger_to_exit_with_effects(
                            passenger,
                            selected_id,
                            true,
                            crate::game_logic::host_command_button_hunt::HUNT_CMD_FROM_PLAYER,
                            &mut self.ui,
                        )
                    {
                        ordered = true;
                    }
                }
                continue;
            }

            let is_contained = matches!(
                selected_obj.ai_state(),
                AIState::Docked | AIState::Garrisoned | AIState::Entering | AIState::Docking
            );
            let in_tunnel = self
                .game_logic
                .tunnel_network_registry()
                .player_holding_unit(selected_id)
                .is_some();
            let in_cave = self
                .game_logic
                .cave_networks()
                .index_holding_unit(selected_id)
                .is_some();
            if !is_contained && !in_tunnel && !in_cave {
                continue;
            }

            // privateExit defaults objectToExit to getContainedBy().  Cave and
            // tunnel network occupants can have a communal rather than local
            // membership, so retain their prior exit-mouth fallback.
            let container_id = selected_obj.container_id().or_else(|| {
                if in_cave {
                    self.game_logic
                        .cave_networks()
                        .index_holding_unit(selected_id)
                        .and_then(|idx| {
                            self.game_logic
                                .cave_networks()
                                .cave_ids_for_index(idx)
                                .into_iter()
                                .next()
                        })
                } else {
                    None
                }
            });
            let Some(container_id) = container_id else {
                continue;
            };
            if self
                .game_logic
                .host_object(container_id)
                .is_some_and(|c| c.is_subdued_disabled())
            {
                continue;
            }
            if seen_units.insert(selected_id)
                && self.game_logic.order_owned_passenger_to_exit_with_effects(
                    selected_id,
                    container_id,
                    true,
                    crate::game_logic::host_command_button_hunt::HUNT_CMD_FROM_PLAYER,
                    &mut self.ui,
                )
            {
                ordered = true;
            }
        }

        Ok(if ordered {
            CommandResult::Success
        } else {
            CommandResult::InvalidCommand
        })
    }

    pub(crate) fn execute_evacuate(
        &mut self,
        units: &[ObjectId],
    ) -> generals_sim::GameLogicResult<CommandResult> {
        // C++ AIGroup::groupEvacuate (AIGroup.cpp:2408-2440):
        //  - airborne aircraft: dest Z = terrain height, then aiMoveToAndEvacuate
        //  - structures without AI: orderAllPassengersToExit
        //  - other AI containers: aiEvacuate
        let mut ground_containers: Vec<ObjectId> = Vec::new();
        let mut railed_ferries: Vec<ObjectId> = Vec::new();
        let mut airborne_jobs: Vec<(ObjectId, Vec3)> = Vec::new();
        for &unit_id in units {
            let Some(obj) = self.game_logic.host_object(unit_id) else {
                continue;
            };
            if !obj.is_alive() {
                continue;
            }
            // C++ AIUpdateInterface::privateEvacuate — DISABLED_SUBDUED.
            if obj.is_subdued_disabled() {
                continue;
            }
            let is_container =
                obj.can_contain() || obj.is_kind_of(crate::game_logic::KindOf::Structure);
            if !is_container {
                continue;
            }
            if obj.is_railed_transport() {
                railed_ferries.push(unit_id);
                continue;
            }
            let airborne =
                obj.is_kind_of(crate::game_logic::KindOf::Aircraft) && obj.status.airborne_target;
            if airborne {
                let pos = obj.get_position();
                // AIGroup.cpp:2418-2421 first chooses the highest wall or
                // bridge at/below the aircraft, then asks for that layer's
                // height. Raw ground belongs to this world, including zero.
                let dest_y = self
                    .game_logic
                    .evacuation_surface_height(pos, obj.motion.surface.ground_height);
                airborne_jobs.push((unit_id, Vec3::new(pos.x, dest_y, pos.z)));
            } else {
                ground_containers.push(unit_id);
            }
        }

        let mut any = false;
        for ferry_id in railed_ferries {
            if self
                .game_logic
                .railed_transport_unload_all_with_effects(ferry_id, &mut self.ui)?
            {
                any = true;
            }
        }
        for (unit_id, dest) in airborne_jobs {
            // Path to ground, then unload. Do not execute_exit while airborne.
            if matches!(
                self.execute_move_to_and_evacuate(&[unit_id], dest, false)?,
                CommandResult::Success
            ) {
                any = true;
            }
        }
        if !ground_containers.is_empty() {
            if matches!(
                self.execute_exit(&ground_containers)?,
                CommandResult::Success
            ) {
                any = true;
            }
        }

        Ok(if any {
            self.game_logic.queue_picked_unit_voice(
                units,
                crate::game_logic::audio_dispatch_impl::UnitVoiceSlot::Unload,
            );
            CommandResult::Success
        } else {
            // Fail-closed: no containers selected (unlike Exit which can free passengers).
            CommandResult::InvalidCommand
        })
    }

    /// C++ AIGroup::groupMoveToAndEvacuate / AndExit.
    /// Path capable containers to `destination`, then unload on arrival.
    /// `and_exit` marks the transport for self-removal after unload (script exit residual).
    pub(crate) fn execute_move_to_and_evacuate(
        &mut self,
        units: &[ObjectId],
        destination: Vec3,
        and_exit: bool,
    ) -> generals_sim::GameLogicResult<CommandResult> {
        self.execute_move_to_and_evacuate_with_source(
            units,
            destination,
            and_exit,
            crate::game_logic::HUNT_CMD_FROM_PLAYER,
        )
    }

    /// Script/AI callers share the same receiving-world path but retain their
    /// original command source for synchronous AI callbacks.
    pub(crate) fn execute_move_to_and_evacuate_with_source(
        &mut self,
        units: &[ObjectId],
        destination: Vec3,
        and_exit: bool,
        source: u32,
    ) -> generals_sim::GameLogicResult<CommandResult> {
        if !destination.x.is_finite() || !destination.y.is_finite() || !destination.z.is_finite() {
            return Ok(CommandResult::InvalidLocation);
        }
        let mut any = false;
        for &unit_id in units {
            let can = match self.game_logic.host_object(unit_id) {
                Some(obj)
                    if obj.is_alive()
                        && !obj.is_subdued_disabled()
                        && obj.can_move()
                        && (obj.can_contain()
                            || obj.is_kind_of(crate::game_logic::KindOf::Aircraft)
                            || !obj.contained_units().is_empty()) =>
                {
                    true
                }
                _ => false,
            };
            if !can {
                continue;
            }
            if source != crate::game_logic::HUNT_CMD_FROM_PLAYER {
                if let Some(object) = self.game_logic.host_object_mut(unit_id) {
                    object.orders.last_command_source = source;
                }
            }
            if self.game_logic.apply_locked_transport_command(unit_id) {
                if source == crate::game_logic::HUNT_CMD_FROM_PLAYER {
                    if let Some(object) = self.game_logic.host_object_mut(unit_id) {
                        object.orders.last_command_source = source;
                    }
                }
                any = true;
                continue;
            }
            let frame = self.game_logic.get_current_frame() as u32;
            let taking_off = if let Some(obj) = self.game_logic.host_object_mut(unit_id) {
                let name = obj.identity.template_name.clone();
                if obj.aircraft.chinook_ai.is_none()
                    && crate::game_logic::host_combat_chinook::is_chinook_hull_template(&name)
                {
                    if crate::game_logic::host_combat_chinook::is_authored_combat_chinook(
                        &obj.thing().template,
                    ) {
                        obj.install_combat_chinook_transport(frame);
                    } else {
                        obj.install_chinook_transport();
                    }
                }
                let p = obj.get_position();
                if let Some(ai) = obj.aircraft.chinook_ai.as_mut() {
                    ai.pos = [p.x, p.z, p.y];
                    ai.command_evac([destination.x, destination.z, destination.y], and_exit);
                    ai.state
                        == generals_sim::chinook::ChinookAiState::TakingOff
                } else {
                    false
                }
            } else {
                false
            };
            if taking_off {
                let _ = self
                    .game_logic
                    .unit_command_set_pending_evacuate(unit_id, true, and_exit, true);
                any = true;
                continue;
            }

            // The entered C++ transport state locks its parent machine.
            if !self
                .game_logic
                .unit_command_set_pending_evacuate(unit_id, true, and_exit, true)
            {
                continue;
            }
            if self.path_to_goal_with_state(unit_id, destination, AIState::Moving)? {
                if let Some(object) = self.game_logic.host_object_mut(unit_id) {
                    object.unit_ai_runtime.update_transport_movement(|movement| {
                        movement.activate_team_on_evacuate = true;
                    });
                }
                any = true;
            } else {
                // A failed onEnter never invokes the state's update callback.
                // Clear the inert continuation; delayed path failures are handled
                // by the actual movement phase after admission.
                let _ = self
                    .game_logic
                    .unit_command_set_pending_evacuate(unit_id, false, false, false);
            }
        }
        Ok(if any {
            CommandResult::Success
        } else {
            CommandResult::InvalidCommand
        })
    }

    pub(super) fn execute_dock(
        &mut self,
        units: &[ObjectId],
        target_id: ObjectId,
    ) -> generals_sim::GameLogicResult<CommandResult> {
        let target_pos = match self.game_logic.host_object(target_id) {
            Some(target)
                if target.is_alive()
                    && !target.status.under_construction
                    && !target.status.sold =>
            {
                target.get_position()
            }
            _ => return Ok(CommandResult::InvalidTarget),
        };

        let mut issued = false;
        for &unit_id in units {
            let Some(dock_kind) = self.can_issue_dock(unit_id, target_id) else {
                continue;
            };

            let state = match dock_kind {
                crate::game_logic::DockKind::SupplyCenter => {
                    if !self
                        .game_logic
                        .unit_command_return_supplies_with_bones(unit_id, target_id, self.ui.pristine_bones)
                    {
                        continue;
                    }
                    AIState::ReturningResources
                }
                crate::game_logic::DockKind::SupplyWarehouse => {
                    if !self
                        .game_logic
                        .unit_command_dock_at_supply_warehouse_with_bones(unit_id, target_id, self.ui.pristine_bones)
                    {
                        continue;
                    }
                    AIState::Gathering
                }
                crate::game_logic::DockKind::RailedTransport => {
                    if !self
                        .game_logic
                        .unit_command_dock_at_railed_transport(unit_id, target_id)
                    {
                        continue;
                    }
                    AIState::Docking
                }
                crate::game_logic::DockKind::None => continue,
            };

            if self.path_to_goal_with_state(unit_id, target_pos, state)?
                || self
                    .game_logic
                    .host_object(unit_id)
                    .is_some_and(|unit| unit.get_position().distance(target_pos) <= 0.1)
            {
                issued = true;
            }
        }
        Ok(if issued {
            self.game_logic.queue_picked_unit_voice(
                units,
                crate::game_logic::audio_dispatch_impl::UnitVoiceSlot::Supply,
            );
            CommandResult::Success
        } else {
            CommandResult::InvalidCommand
        })
    }

    pub(super) fn execute_combat_drop(
        &mut self,
        units: &[ObjectId],
        target: &DropTarget,
    ) -> generals_sim::GameLogicResult<CommandResult> {
        // C++ ChinookAIUpdate::privateCombatDrop → MOVE_TO_COMBAT_DROP then
        // DO_COMBAT_DROP hover-rappel. Not MOVE_TO_AND_EVAC (land + dump).
        debug!("Executing combat drop at {:?}", target);
        let (dest, object_target) = match target {
            DropTarget::Location(pos) => (*pos, None),
            DropTarget::Object(target_id) => {
                let Some(target_obj) = self.game_logic.host_object(*target_id) else {
                    return Ok(CommandResult::InvalidTarget);
                };
                (target_obj.get_position(), Some(*target_id))
            }
        };
        // C++ MoveToBldg: geom.getMaxHeightAbovePosition(), not object world Y.
        let bldg_h = object_target.and_then(|tid| {
            self.game_logic.host_object(tid).and_then(|o| {
                if o.is_alive() && o.is_kind_of(crate::game_logic::KindOf::Structure) {
                    Some((*o.geometry_info()).max_height_above_position())
                } else {
                    None
                }
            })
        });
        let mut any = false;
        for &unit_id in units {
            let is_chinook = self.game_logic.host_object(unit_id).is_some_and(|o| {
                o.is_alive()
                    && (o.is_combat_chinook_style_container()
                        || o.aircraft.chinook_ai.is_some()
                        || crate::game_logic::host_combat_chinook::is_regular_chinook_template(
                            &o.identity.template_name,
                        ))
            });
            if !is_chinook {
                continue;
            }
            if crate::command_executor::leftover::host_rappeller_count(self.game_logic, unit_id)
                == 0
            {
                continue;
            }
            if let Some(tid) = object_target {
                let allowed = match (
                    self.game_logic.host_object(unit_id),
                    self.game_logic.host_object(tid),
                ) {
                    (Some(chinook), Some(tgt)) => {
                        crate::game_logic::host_combat_chinook::combat_drop_into_allowed(
                            tgt.is_alive(),
                            tgt.status.under_construction,
                            tgt.status.sold,
                            &tgt.identity.template_name,
                            tgt.thing().template.transport.contain_module.kind
                                != crate::game_logic::ContainModuleKind::None
                                || tgt.can_contain()
                                || tgt.is_garrison_contain(),
                            tgt.thing().template.transport.contain_module.kind.is_heal_contain(),
                            chinook.active_body_ledger.health.current >= chinook.active_body_ledger.health.maximum,
                            tgt.is_faction_structure(),
                        )
                    }
                    _ => false,
                };
                if !allowed {
                    continue;
                }
                let _ = self
                    .game_logic
                    .unit_command_set_order_target(unit_id, Some(tid));
            }
            let mut hover = dest;
            let frame = self.game_logic.get_current_frame() as u32;
            if let Some(obj) = self.game_logic.host_object_mut(unit_id) {
                if obj.aircraft.chinook_ai.is_none() {
                    if crate::game_logic::host_combat_chinook::is_regular_chinook_template(
                        &obj.identity.template_name,
                    ) {
                        obj.install_chinook_transport();
                    } else {
                        obj.install_combat_chinook_transport(frame);
                    }
                }
                let p = obj.get_position();
                if let Some(ai) = obj.aircraft.chinook_ai.as_mut() {
                    ai.pos = [p.x, p.z, p.y];
                    ai.combat_drop_target = object_target.map(|id| id.0);
                    ai.command_combat_drop([dest.x, dest.z, dest.y], bldg_h);
                    hover.y = ai.combat_drop_dest_z;
                }
            }
            let _ = self
                .game_logic
                .unit_command_set_pending_evacuate(unit_id, true, false, true);
            if self.path_to_goal_with_state(unit_id, hover, AIState::Moving)? {
                any = true;
            } else if let Some(obj) = self.game_logic.host_object_mut(unit_id) {
                if let Some(ai) = obj.aircraft.chinook_ai.as_mut() {
                    let entry = ai.arrive_for_combat_drop();
                    self.game_logic.apply_chinook_flight_entry(unit_id, entry, &mut self.ui)?;
                }
                any = true;
                self.game_logic.evacuate_container_now_with_effects(
                    unit_id,
                    false,
                    &mut self.ui,
                )?;
            }
        }
        Ok(if any {
            // C++ CommandXlat.cpp:348-352 MSG_COMBATDROP_AT_* → PerUnitSound VoiceCombatDrop (skip=true).
            self.game_logic.queue_picked_unit_voice(
                units,
                crate::game_logic::audio_dispatch_impl::UnitVoiceSlot::CombatDrop,
            );
            CommandResult::Success
        } else {
            CommandResult::InvalidCommand
        })
    }
}
