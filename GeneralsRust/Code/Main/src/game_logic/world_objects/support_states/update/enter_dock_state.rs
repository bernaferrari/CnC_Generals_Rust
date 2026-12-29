use super::*;
use crate::game_logic::{ContainModuleKind, DockKind, ScriptPresentationEffects};
use generals_sim::{GameLogicResult, time::LOGIC_HZ};

/// A request can name a carrier whose actual seats belong to a child bunker.
/// Resolve it once, after the special pilot and railway actions have declined.
#[derive(Clone, Copy)]
struct Boarding {
    rider: ObjectId,
    carrier: ObjectId,
    position: Vec3,
    is_structure: bool,
    pool: SeatPool,
    role: TransportRole,
    already_aboard: bool,
    space: bool,
}

#[derive(Clone, Copy)]
enum SeatPool {
    Local,
    Tunnel(u32),
    Cave(i32),
}

#[derive(Clone, Copy, PartialEq)]
enum TransportRole {
    Bunker,
    BattleBus,
    Technical,
    CombatCycle,
    Chinook,
    ListeningOutpost,
    TroopCrawler,
    Ordinary,
}

type CaveCapture = (i32, generals_sim::cave::CaveCaptureEvent);

enum Reservation {
    Refused,
    TrackerFull,
    Accepted(Option<CaveCapture>),
}

impl SeatPool {
    fn of(carrier: &Object) -> Self {
        if carrier.is_tunnel_network_style_container() {
            Self::Tunnel(carrier.tunnel_system_key())
        } else if carrier.is_cave_style_container() {
            Self::Cave(carrier.transit.passengers.cave_index)
        } else {
            Self::Local
        }
    }

    fn shared(self) -> bool {
        !matches!(self, Self::Local)
    }

    fn has_space(self, world: &GameLogic) -> bool {
        match self {
            Self::Tunnel(player) => world
                .economy
                .infrastructure
                .tunnel_network
                .has_capacity(player),
            Self::Cave(index) => world.economy.infrastructure.cave_system.has_capacity(index),
            Self::Local => true,
        }
    }

    /// Reserve both rosters before changing world membership, selection or sound.
    /// The tracker can refuse a stale duplicate even when it has room.
    fn reserve(
        self,
        world: &mut GameLogic,
        carrier: ObjectId,
        rider: ObjectId,
        already_aboard: bool,
    ) -> Reservation {
        let Some(team) = world.objects.get(&rider).map(|r| r.team) else {
            return Reservation::Refused;
        };
        let Some(hull) = world.objects.get_mut(&carrier) else {
            return Reservation::Refused;
        };
        if !already_aboard {
            let added = if self.shared() {
                hull.add_shared_tracker_occupant(rider)
            } else {
                hull.add_occupant(rider)
            };
            if !added {
                return Reservation::Refused;
            }
        }
        let infrastructure = &mut world.economy.infrastructure;
        let (accepted, capture) = match self {
            Self::Local => return Reservation::Accepted(None),
            Self::Tunnel(key) => (
                infrastructure
                    .tunnel_network
                    .record_enter(key, rider, carrier),
                None,
            ),
            Self::Cave(index) => {
                let (ok, event) = infrastructure
                    .cave_system
                    .record_enter(index, rider, carrier, team);
                (ok, Some((index, event)))
            }
        };
        if accepted {
            Reservation::Accepted(capture)
        } else {
            hull.remove_occupant_with_partition_owner(
                rider,
                &mut world.events.ownership_events,
                &mut world.partition_manager,
            );
            Reservation::TrackerFull
        }
    }

    fn passenger_state(self, carrier: &Object) -> AIState {
        if !self.shared()
            && carrier.is_kind_of(KindOf::Structure)
            && !carrier
                .thing()
                .template
                .transport
                .contain_module
                .kind
                .is_heal_contain()
        {
            AIState::Garrisoned
        } else {
            AIState::Docked
        }
    }
}

/// An ordered arrival retains the original selection owner, including
/// neutral riders. Collision entry reads the owner after onContaining.
enum SelectionOwner {
    AtArrival(Option<u32>),
    AfterCallback,
}

/// Freeze the module rules before ejecting occupants. Capacity and rider
/// eligibility must be read afterwards, from the surviving actors.
struct ContactPolicy {
    pool: SeatPool,
    garrison: bool,
    transport: bool,
    rail: bool,
}

impl ContactPolicy {
    fn of(hull: &Object) -> Self {
        let pool = SeatPool::of(hull);
        let kind = hull.thing().template.transport.contain_module.kind;
        Self {
            pool,
            garrison: !pool.shared() && hull.is_garrison_contain(),
            transport: hull.normal_enter_uses_transport_slots()
                && matches!(
                    kind,
                    ContainModuleKind::Transport | ContainModuleKind::RailedTransport
                ),
            rail: kind == ContainModuleKind::RailedTransport,
        }
    }

    fn accepts(&self, world: &GameLogic, unit: &Object, hull: &Object) -> bool {
        if self.pool.shared() {
            return !unit.is_kind_of(KindOf::Aircraft) && self.pool.has_space(world);
        }
        if self.garrison {
            let module = &hull.thing().template.transport.contain_module;
            return hull.garrison_container_accepts_entry()
                && !unit.is_kind_of(KindOf::NoGarrison)
                && module.kind_masks_admit(unit.kind_of_cpp_mask())
                && hull.allows_normal_enter_for_relationship(
                    world.normal_enter_relationship(unit, hull),
                )
                && hull.has_capacity_for(1);
        }
        !self.transport
            || world
                .transport_entry_slots(unit, hull)
                .is_some_and(|slots| {
                    world
                        .normal_enter_available_capacity_for(unit.id, hull.id)
                        .is_some_and(|free| free >= slots)
                })
    }

    fn reserve(
        &self,
        world: &mut GameLogic,
        pair: &BoardingPair,
        effects: &mut ScriptPresentationEffects<'_>,
    ) -> GameLogicResult<Reservation> {
        let (carrier, rider) = (pair.carrier.id(), pair.rider.id());
        if self.garrison || self.transport {
            world
                .kick_other_controller_occupants_for_enter_with_effects(carrier, rider, effects)?;
        }
        if !pair
            .actors(world)
            .is_some_and(|(unit, hull)| self.accepts(world, unit, hull))
        {
            return Ok(Reservation::Refused);
        }
        // The rail module handles its own trap before redeployment.
        if !self.rail
            && (self.garrison || self.transport || self.pool.shared())
            && world
                .should_cancel_containment_after_booby_trap_with_effects(carrier, rider, effects)?
        {
            return Ok(Reservation::Refused);
        }
        if !pair
            .actors(world)
            .is_some_and(|(unit, _)| unit.transit.contained_by.is_none())
        {
            return Ok(Reservation::Refused);
        }
        if self.garrison {
            world.validate_garrison_owner_team_transfer(carrier, rider)?;
        }
        if self.rail {
            return Ok(if pair.board_rail(world, effects)? {
                Reservation::Accepted(None)
            } else {
                Reservation::Refused
            });
        }

        let reservation = self.pool.reserve(world, carrier, rider, false);
        if matches!(reservation, Reservation::Accepted(_)) {
            if self.pool.shared() {
                world.stamp_contained_by_frame(rider, world.timing.frame);
            }
            world.stamp_player_who_entered(carrier, rider);
        }
        Ok(reservation)
    }
}

/// Both sides must survive callbacks. A visual generation is not the
/// lifetime of an actor, especially across replacement in the same frame.
struct BoardingPair {
    rider: crate::game_logic::ActorHandle,
    carrier: crate::game_logic::ActorHandle,
}

impl BoardingPair {
    fn new(world: &GameLogic, rider: ObjectId, carrier: ObjectId) -> Option<Self> {
        Some(Self {
            rider: world.objects.handle(rider)?,
            carrier: world.objects.handle(carrier)?,
        })
    }

    fn actors<'a>(&self, world: &'a GameLogic) -> Option<(&'a Object, &'a Object)> {
        world
            .objects
            .resolve(&self.rider)
            .zip(world.objects.resolve(&self.carrier))
    }

    /// Redeployment may consume the contact without actually retaining
    /// the rider. Only finish an order once the rail module publishes it.
    fn board_rail(
        &self,
        world: &mut GameLogic,
        effects: &mut ScriptPresentationEffects<'_>,
    ) -> GameLogicResult<bool> {
        let carrier = self.carrier.id();
        let entered = world
            .railed_add_contained_with_effects(carrier, self.rider.id(), effects)
            .map_err(generals_sim::GameLogicError::Configuration)?;
        Ok(entered
            && self
                .actors(world)
                .is_some_and(|(unit, _)| unit.transit.contained_by == Some(carrier)))
    }

    fn stop_at_carrier(&self, world: &mut GameLogic) {
        if let Some(unit) = world.objects.resolve_mut(&self.rider) {
            unit.stop_moving(&mut crate::game_logic::ObjectAudio::queue(
                &mut world.queued_audio_events,
            ));
            unit.set_status_attacking(false);
            unit.targeting.target_location = None;
            unit.set_status_force_attack(false);
            unit.targeting.target = Some(self.carrier.id());
        }
    }

    /// OpenContain::addToContain moves the actor first, runs onContaining,
    /// then publishes the rider's onContainedBy reference.
    fn publish(
        &self,
        world: &mut GameLogic,
        pool: SeatPool,
        capture: Option<CaveCapture>,
        enclosing: bool,
        effects: &mut ScriptPresentationEffects<'_>,
    ) -> GameLogicResult<bool> {
        let (carrier, rider) = (self.carrier.id(), self.rider.id());
        if self.actors(world).is_none() {
            return Ok(false);
        }
        let admitted = if pool.shared() {
            world.apply_shared_contain_on_enter(carrier, rider, capture, effects)?
        } else {
            world.apply_owned_transport_contain_on_enter(carrier, rider, effects)
        };
        if !admitted || world.objects.resolve(&self.carrier).is_none() {
            return Ok(false);
        }
        let Some(unit) = world.objects.resolve_mut(&self.rider) else {
            return Ok(false);
        };
        unit.finish_containment_reference_with_partition_owner(
            Some(carrier),
            enclosing,
            &mut world.partition_manager,
        );
        Ok(true)
    }
}

impl GameLogic {
    /// OpenContain::onCollide has already reached the door. A refused seat
    /// leaves the rest of the collide walk intact. Lost actors stop the walk.
    pub(in crate::game_logic) fn board_on_contact(
        &mut self,
        rider: ObjectId,
        carrier: ObjectId,
        effects: &mut ScriptPresentationEffects<'_>,
    ) -> GameLogicResult<bool> {
        let Some(pair) = BoardingPair::new(self, rider, carrier) else {
            return Ok(false);
        };
        let Some(hull) = self.objects.resolve(&pair.carrier) else {
            return Ok(false);
        };
        let policy = ContactPolicy::of(hull);
        let Reservation::Accepted(capture) = policy.reserve(self, &pair, effects)? else {
            return Ok(pair.actors(self).is_some());
        };
        let pool = policy.pool;
        let Some((unit, hull)) = pair.actors(self) else {
            return Ok(false);
        };
        let state = pool.passenger_state(hull);
        let enclosing = hull.is_enclosing_container_for(unit);
        if pool.shared() {
            let position = hull.get_position();
            if enclosing {
                self.change_owned_containment_world_membership_with_track_effects(
                    rider, false, effects,
                );
                if !self.set_owned_object_position_with_effects(
                    rider,
                    position,
                    self.timing.frame,
                    effects,
                ) {
                    return Ok(false);
                }
            }
            if !pair.publish(self, pool, capture, enclosing, effects)? {
                return Ok(false);
            }
            self.play_container_load_sound(carrier, effects);
        } else if !policy.rail {
            Self::set_owned_containment_in_parts(
                &mut self.objects,
                &mut self.partition_manager,
                &mut self.roster.ai_groups,
                &mut self.pathfinding_system,
                rider,
                Some(carrier),
                enclosing,
            );
        }
        let Some(unit) = self.objects.resolve_mut(&pair.rider) else {
            return Ok(false);
        };
        unit.set_ai_state(
            state,
            self.timing.frame,
            &mut crate::game_logic::ObjectAudio::queue(&mut self.queued_audio_events),
        );
        unit.status.moving = false;
        if !self.apply_owned_transport_contain_on_enter(carrier, rider, effects) {
            return Ok(false);
        }
        self.admit_object_drawable_deselection(rider);
        if policy.garrison {
            self.notify_garrison_entry(carrier, rider, SelectionOwner::AfterCallback, effects)?;
            self.play_container_enter_sound(carrier, effects);
        }
        Ok(pair.actors(self).is_some())
    }

    fn notify_garrison_entry(
        &mut self,
        carrier: ObjectId,
        rider: ObjectId,
        selection: SelectionOwner,
        effects: &mut ScriptPresentationEffects<'_>,
    ) -> GameLogicResult<()> {
        self.record_garrison_enter();
        self.apply_garrison_contain_on_enter_with_effects(carrier, rider, effects)?;
        let owner = match selection {
            SelectionOwner::AtArrival(owner) => owner,
            SelectionOwner::AfterCallback => {
                self.objects.get(&rider).and_then(|r| r.owner_player_id)
            }
        };
        if let Some(player) = owner.and_then(|id| self.roster.players.get_mut(&id)) {
            player.selected_objects.retain(|id| *id != rider);
        }
        self.admit_local_drawable_deselected(rider);
        Ok(())
    }

    pub(super) fn tick_entering_docking_support_state(
        &mut self,
        object_id: ObjectId,
        effects: &mut ScriptPresentationEffects<'_>,
    ) -> GameLogicResult<()> {
        // Read the live order after quick-exit and ability callbacks.
        let Some(rider) = self.objects.get(&object_id).filter(|o| o.is_alive()) else {
            return Ok(());
        };
        let state = rider.ai_state();
        let Some(container_id) = rider.targeting.target else {
            self.stop_entry(object_id);
            return Ok(());
        };
        let normal_enter = state == AIState::Entering;
        if !normal_enter && state != AIState::Docking {
            return Ok(());
        }
        let can_move = rider.can_move();
        if normal_enter && self.try_pilot_entry(object_id, container_id, effects)? {
            return Ok(());
        }
        if self.can_execute_infantry_unmanned_recrew(object_id, container_id) {
            return self.enter_unmanned_vehicle(object_id, container_id, effects);
        }
        if !normal_enter
            && self.objects.get(&container_id).is_some_and(|dock| {
                dock.thing().template.docking.dock_kind == DockKind::RailedTransport
            })
        {
            return self.approach_rail_dock(object_id, container_id, can_move, effects);
        }
        let Some(entry) = self.prepare_boarding(object_id, container_id, normal_enter, effects)?
        else {
            return Ok(());
        };
        let Some(rider) = self.objects.get(&object_id) else {
            return Ok(());
        };
        let Some(carrier) = self.objects.get(&entry.carrier) else {
            return Ok(());
        };
        let reach = rider.display.selection_radius + carrier.display.selection_radius + 4.;
        if rider.get_position().distance(entry.position) > reach {
            if normal_enter {
                self.path_approach_with_state_ignoring(
                    object_id,
                    entry.position,
                    state,
                    Some(entry.carrier),
                );
            } else {
                self.path_approach_with_state(object_id, entry.position, state);
            }
            return Ok(());
        }
        self.board_at_arrival(entry, normal_enter, effects)
    }

    fn stop_entry(&mut self, id: ObjectId) {
        if let Some(obj) = self.objects.get_mut(&id) {
            let mut audio = crate::game_logic::ObjectAudio::queue(&mut self.queued_audio_events);
            obj.clear_target(&mut audio);
            obj.stop_moving(&mut audio);
        }
    }

    fn try_pilot_entry(
        &mut self,
        object_id: ObjectId,
        container_id: ObjectId,
        effects: &mut ScriptPresentationEffects<'_>,
    ) -> GameLogicResult<bool> {
        let Some(vehicle) = self.objects.get(&container_id) else {
            return Ok(false);
        };
        if vehicle.status.under_construction || vehicle.status.sold || vehicle.is_subdued_disabled()
        {
            return Ok(false);
        }
        // An unmanned vehicle always takes precedence over promotion.
        let recrew = self.can_execute_pilot_recrew(object_id, container_id);
        if !recrew && !self.can_execute_pilot_promotion(object_id, container_id) {
            return Ok(false);
        }
        let Some(pilot) = self.objects.get(&object_id) else {
            return Ok(false);
        };
        let pilot_pos = pilot.get_position();
        let vehicle_pos = vehicle.get_position();
        let enter_range = pilot.display.selection_radius + vehicle.display.selection_radius + 4.;
        if pilot.can_move() && pilot_pos.distance(vehicle_pos) > enter_range {
            // AIEnterState inherits AIInternalMoveToState's pending
            // request and only recomputes a usable path when blocked
            // or when the goal moved beyond the source tolerance.
            let should_repath =
                self.objects.lookup(&object_id).is_some_and(|pilot| {
                    if pilot.motion.blocking.ignored_obstacle_id != Some(container_id) {
                        return true;
                    }
                    if pilot.motion.navigation.waiting_for_path {
                        return false;
                    }
                    const MIN_REPATH_FRAMES: u32 = 10;
                    let goal_moved =
                        self.timing
                            .frame
                            .saturating_sub(pilot.motion.navigation.path_timestamp)
                            > MIN_REPATH_FRAMES
                            && pilot.motion.navigation.requested_destination.is_none_or(
                                |previous| {
                                    !crate::game_logic::is_same_position_residual(
                                        pilot_pos,
                                        previous,
                                        vehicle_pos,
                                    )
                                },
                            );
                    pilot.movement.path.is_empty()
                        || pilot.motion.blocking.is_blocked_and_stuck
                        || pilot.motion.blocking.num_frames_blocked > 2 * LOGIC_HZ
                        || goal_moved
                });
            if should_repath {
                self.path_approach_with_state_ignoring(
                    object_id,
                    vehicle_pos,
                    AIState::Entering,
                    Some(container_id),
                );
            }

            return Ok(true);
        }
        if !recrew {
            self.complete_pilot_promotion(object_id, container_id, effects)?;
            return Ok(true);
        }
        let (pilot_team, pilot_owner_player_id, pilot_level) = (
            pilot.team,
            pilot.owner_player_id,
            pilot.veterancy.experience.level,
        );
        let health_bonus = self.rules.combat_rules.veterancy_health_bonus;
        let transferred = self
            .with_object_recrew_inputs(
                container_id,
                |vehicle, ownership, audio, feedback, partition, locomotors| {
                    vehicle.apply_pilot_recrew_with_veterancy_rules(
                        pilot_team,
                        pilot_owner_player_id,
                        pilot_level,
                        ownership,
                        audio,
                        feedback,
                        partition,
                        &health_bonus,
                        locomotors,
                    )
                },
            )
            .unwrap_or(false);
        self.special_ops
            .unit_abilities
            .usa_pilot
            .record_recrew(transferred);
        self.queue_audio_event(
            AudioEventRequest::new(crate::game_logic::host_usa_pilot::PILOT_RECREW_AUDIO)
                .with_object(container_id)
                .with_position(vehicle_pos)
                .with_priority(170),
        );
        let msg = localization::localize("hud.pilot.recrew", "Vehicle recrewed");
        self.queue_radar_message_for_team(pilot_team, msg);
        self.mark_destroyed_authority_aware(object_id, None);
        self.mark_object_for_destruction_with_effects(object_id, Some(pilot_team), effects)?;

        Ok(true)
    }

    fn enter_unmanned_vehicle(
        &mut self,
        object_id: ObjectId,
        container_id: ObjectId,
        effects: &mut ScriptPresentationEffects<'_>,
    ) -> GameLogicResult<()> {
        let Some(rider) = self.objects.get(&object_id) else {
            return Ok(());
        };
        let Some(vehicle) = self.objects.get(&container_id) else {
            return Ok(());
        };
        let vehicle_pos = vehicle.get_position();
        let reach = rider.display.selection_radius + vehicle.display.selection_radius + 4.;
        if rider.can_move() && rider.get_position().distance(vehicle_pos) > reach {
            if let Some(rider) = self.objects.get_mut(&object_id) {
                rider.motion.blocking.ignored_obstacle_id = Some(container_id);
            }
            self.path_approach_with_state_ignoring(
                object_id,
                vehicle_pos,
                AIState::Entering,
                Some(container_id),
            );
        } else {
            self.complete_infantry_unmanned_recrew(object_id, container_id, effects)?;
        }
        Ok(())
    }

    fn approach_rail_dock(
        &mut self,
        object_id: ObjectId,
        container_id: ObjectId,
        can_move: bool,
        effects: &mut ScriptPresentationEffects<'_>,
    ) -> GameLogicResult<()> {
        let Some(dock) = self.objects.get(&container_id) else {
            return Ok(());
        };
        if dock.transit.railed_dock.docking.is_some_and(|reference| {
            reference.id == object_id
                && self.objects.get(&object_id).is_some_and(|rider| {
                    rider.display.visual_object_generation == reference.generation
                })
        }) {
            return Ok(());
        }
        if !dock.is_alive() || dock.status.under_construction || !can_move {
            self.cancel_dock_reservation(object_id);
            return Ok(());
        }
        // AIDock cancels an active entry/dock move when the dock closes.
        if !dock.transit.railed_dock.dock_open {
            self.cancel_dock_reservation(object_id);
            return Ok(());
        }
        if self.try_claim_railed_dock(container_id, object_id, effects)? {
            let clear_to_enter = self.railed_dock_accepts_rider(container_id, object_id);
            if clear_to_enter {
                let config = self.railed_dock_config(container_id).ok_or_else(|| {
                    generals_sim::GameLogicError::Configuration(
                        "railed dock requires receiving RailedTransportDockUpdate module data"
                            .into(),
                    )
                })?;
                self.railed_dock_approach(container_id, object_id, config, effects)
                    .map_err(generals_sim::GameLogicError::Configuration)?;
            }
        }

        Ok(())
    }

    fn prepare_boarding(
        &mut self,
        object_id: ObjectId,
        container_id: ObjectId,
        normal_enter: bool,
        effects: &mut ScriptPresentationEffects<'_>,
    ) -> GameLogicResult<Option<Boarding>> {
        let requested_container_id = container_id;
        let container_id = if normal_enter {
            self.redirected_containment_owner(container_id)
        } else {
            container_id
        };
        // A held passenger exits through the shared tracker; it
        // cannot be re-admitted at another entrance. C++
        // OpenContain::addToContain rejects already-contained
        // objects, while cross-entrance exit uses AI_EXIT.
        let shared_target = self.objects.get(&container_id).is_some_and(|container| {
            container.is_tunnel_network_style_container() || container.is_cave_style_container()
        });
        if shared_target
            && (self
                .objects
                .get(&object_id)
                .is_some_and(|rider| rider.transit.contained_by.is_some())
                || self
                    .economy
                    .infrastructure
                    .tunnel_network
                    .player_holding_unit(object_id)
                    .is_some()
                || self
                    .economy
                    .infrastructure
                    .cave_system
                    .index_holding_unit(object_id)
                    .is_some())
        {
            return Ok(None);
        }
        // C++ OpenContain::onCollide ejects foreign riders first,
        // then isValidContainerFor + addToContain.
        if normal_enter {
            self.eject_foreign_occupants_on_enter_with_effects(container_id, object_id, effects)?;
        }

        if normal_enter && !self.can_unit_enter_normal_target(object_id, requested_container_id) {
            self.stop_entry(object_id);
            if let Some(rider) = self.objects.get_mut(&object_id) {
                rider.set_ai_state(
                    AIState::Idle,
                    self.timing.frame,
                    &mut crate::game_logic::ObjectAudio::queue(&mut self.queued_audio_events),
                );
            }
            return Ok(None);
        }
        let Some(carrier) = self.objects.get(&container_id) else {
            self.stop_entry(object_id);
            return Ok(None);
        };
        let Some(rider) = self.objects.get(&object_id) else {
            return Ok(None);
        };
        if !rider.can_move()
            || !carrier.is_alive()
            || carrier.status.under_construction
            || !carrier.can_contain()
            || (!normal_enter && !self.dock_allows(rider, carrier))
        {
            self.stop_entry(object_id);
            return Ok(None);
        }
        let pool = SeatPool::of(carrier);
        let space = if normal_enter {
            self.normal_enter_available_capacity_for(object_id, container_id)
                .is_some_and(|n| n > 0)
        } else {
            carrier.has_capacity_for(1)
        };
        Ok(Some(Boarding {
            rider: object_id,
            carrier: container_id,
            position: carrier.get_position(),
            pool,
            role: self.transport_role(carrier),
            is_structure: carrier.is_kind_of(KindOf::Structure),
            already_aboard: carrier.contained_unit_ids().contains(&object_id),
            space,
        }))
    }

    fn transport_role(&self, carrier: &crate::game_logic::Object) -> TransportRole {
        if carrier
            .transit
            .contained_by
            .is_some_and(|outer| self.redirected_containment_owner(outer) == carrier.id)
        {
            TransportRole::Bunker
        } else if carrier.is_battle_bus_style_container() {
            TransportRole::BattleBus
        } else if carrier.is_technical_style_container() {
            TransportRole::Technical
        } else if carrier.is_combat_cycle_style_container() {
            TransportRole::CombatCycle
        } else if carrier.is_combat_chinook_style_container() {
            TransportRole::Chinook
        } else if carrier.is_listening_outpost_style_container() {
            TransportRole::ListeningOutpost
        } else if carrier.is_troop_crawler_style_container() {
            TransportRole::TroopCrawler
        } else {
            TransportRole::Ordinary
        }
    }

    /// Dock orders have extra ownership and rider restrictions. Normal
    /// entry already went through the authored ContainModule admission.
    fn dock_allows(
        &self,
        rider: &crate::game_logic::Object,
        carrier: &crate::game_logic::Object,
    ) -> bool {
        let aircraft = rider.is_kind_of(KindOf::Aircraft);
        let tunnel = carrier.is_tunnel_network_style_container();
        if tunnel || carrier.is_cave_style_container() {
            if aircraft {
                return false;
            }
        } else if (carrier.is_kind_of(KindOf::Structure)
            || !matches!(
                self.transport_role(carrier),
                TransportRole::Chinook | TransportRole::Ordinary
            ))
            && (!rider.is_kind_of(KindOf::Infantry) && !self.host_object_is_hero(rider)
                || rider.is_kind_of(KindOf::NoGarrison))
        {
            return false;
        }
        if carrier.is_combat_chinook_style_container()
            && (aircraft || rider.is_kind_of(KindOf::HugeVehicle))
        {
            return false;
        }
        if tunnel
            && matches!((rider.owner_player_id, carrier.owner_player_id), (Some(a), Some(b)) if a != b)
        {
            return false;
        }
        carrier.team == rider.team
            || carrier.team == Team::Neutral
            || (!carrier.is_faction_structure()
                && self.stealth_garrison_occupant_counts(carrier).1 == 0)
    }

    fn has_boarding_space(
        &mut self,
        entry: Boarding,
        effects: &mut ScriptPresentationEffects<'_>,
    ) -> GameLogicResult<bool> {
        if entry.pool.shared() {
            return Ok(entry.pool.has_space(self));
        }
        self.kick_other_controller_occupants_for_enter_with_effects(
            entry.carrier,
            entry.rider,
            effects,
        )?;
        Ok(entry.already_aboard
            || entry.space
            || self.objects.get(&entry.carrier).is_some_and(|c| {
                c.has_capacity_for(1) || c.contained_unit_ids().contains(&entry.rider)
            }))
    }

    fn board_at_arrival(
        &mut self,
        entry: Boarding,
        normal_enter: bool,
        effects: &mut ScriptPresentationEffects<'_>,
    ) -> GameLogicResult<()> {
        let Boarding {
            rider: object_id,
            carrier: container_id,
            already_aboard: container_has_unit,
            ..
        } = entry;
        if normal_enter
            && self.objects.get(&container_id).is_some_and(|c| {
                c.thing().template.transport.contain_module.kind == ContainModuleKind::RiderChange
            })
        {
            if !self.rider_change_enter_at_arrival_with_effects(object_id, container_id, effects)? {
                self.stop_entry(object_id);
            }
            return Ok(());
        }
        if !self.has_boarding_space(entry, effects)? {
            self.stop_entry(object_id);
            return Ok(());
        }
        // C++ ChinookAIUpdate::getAiFreeToExit — WAIT_TO_EXIT while flying.
        if entry.role == TransportRole::Chinook {
            use generals_sim::chinook::{ChinookFlightEntry, ChinookFreeToExit};
            let (allow, entry) = self.objects.get_mut(&container_id).map_or(
                (false, ChinookFlightEntry::None),
                |c| {
                    let p = c.get_position();
                    let moving = c.status.moving;
                    if let Some(ai) = c.aircraft.chinook_ai.as_mut() {
                        ai.pos = [p.x, p.z, p.y];
                        ai.wanting_enter_or_exit = true;
                        ai.parent_idle = !moving;
                        let entry = ai.tick_idle_auto_land();
                        (
                            ai.ai_free_to_exit(false) == ChinookFreeToExit::FreeToExit,
                            entry,
                        )
                    } else {
                        (true, ChinookFlightEntry::None)
                    }
                },
            );
            self.apply_chinook_flight_entry(container_id, entry, effects)?;
            if !allow {
                return Ok(());
            }
        }

        if normal_enter
            && self.objects.get(&container_id).is_some_and(|container| {
                container.thing().template.transport.contain_module.kind
                    == crate::game_logic::ContainModuleKind::RailedTransport
            })
        {
            let Some(pair) = BoardingPair::new(self, object_id, container_id) else {
                return Ok(());
            };
            if !container_has_unit && !pair.board_rail(self, effects)? {
                return Ok(());
            }
            pair.stop_at_carrier(self);
            if let Some(object) = self.objects.resolve_mut(&pair.rider) {
                object.set_ai_state(
                    AIState::Docked,
                    self.timing.frame,
                    &mut crate::game_logic::ObjectAudio::queue(&mut self.queued_audio_events),
                );
                object.set_status_moving(false);
            }
            return Ok(());
        }

        // C++ OpenContain::addToContain checkAndDetonateBoobyTrap(rider).
        if !container_has_unit
            && self.should_cancel_containment_after_booby_trap_with_effects(
                container_id,
                object_id,
                effects,
            )?
        {
            self.stop_entry(object_id);
            return Ok(());
        }
        self.admit_boarding(entry, effects)
    }

    fn admit_boarding(
        &mut self,
        entry: Boarding,
        effects: &mut ScriptPresentationEffects<'_>,
    ) -> GameLogicResult<()> {
        let Boarding {
            rider: object_id,
            carrier: container_id,
            is_structure: container_is_structure,
            already_aboard: container_has_unit,
            ..
        } = entry;
        // GarrisonContain's later onContaining callback changes
        // the building to the first rider's receiving default
        // Team. Validate that required destination before the
        // irreversible roster/contained-by transition below.
        if container_is_structure {
            self.validate_garrison_owner_team_transfer(container_id, object_id)?;
        }

        match entry
            .pool
            .reserve(self, container_id, object_id, container_has_unit)
        {
            Reservation::Accepted(capture) => self.finish_boarding(entry, capture, effects),
            Reservation::TrackerFull => {
                self.stop_entry(object_id);
                Ok(())
            }
            Reservation::Refused => Ok(()),
        }
    }

    fn finish_boarding(
        &mut self,
        entry: Boarding,
        cave_capture: Option<CaveCapture>,
        effects: &mut ScriptPresentationEffects<'_>,
    ) -> GameLogicResult<()> {
        let Boarding {
            rider: object_id,
            carrier: container_id,
            position: container_pos,
            is_structure: container_is_structure,
            ..
        } = entry;
        let shared = entry.pool.shared();
        let Some(pair) = BoardingPair::new(self, object_id, container_id) else {
            return Ok(());
        };
        self.stamp_player_who_entered(container_id, object_id);
        if !shared {
            self.play_container_enter_sound(container_id, effects);
        }

        let Some((rider, carrier)) = pair.actors(self) else {
            return Ok(());
        };
        let container_is_heal_contain = carrier
            .thing()
            .template
            .transport
            .contain_module
            .kind
            .is_heal_contain();
        let enclosing_garrison = carrier.is_enclosing_garrison_container();
        let next_state = entry.pool.passenger_state(carrier);
        let occupant_owner = rider.owner_player_id;
        let transport_callback = self.uses_owned_transport_contain_callback(container_id);
        let needs_callback =
            (transport_callback || shared) && rider.transit.contained_by != Some(container_id);
        self.stamp_contained_by_frame(object_id, self.timing.frame);
        pair.stop_at_carrier(self);
        if needs_callback {
            if enclosing_garrison {
                self.change_owned_containment_world_membership_with_track_effects(
                    object_id, false, effects,
                );
            }
        } else {
            self.set_owned_containment_with_track_effects(
                object_id,
                container_id,
                enclosing_garrison,
                effects,
            );
        }
        // Non-enclosing Fire Base occupants stay at stations.
        if (enclosing_garrison || !container_is_structure)
            && !self.set_owned_object_position_with_effects(
                object_id,
                container_pos,
                self.timing.frame,
                effects,
            )
        {
            return Ok(());
        }
        if needs_callback
            && !pair.publish(self, entry.pool, cave_capture, enclosing_garrison, effects)?
        {
            return Ok(());
        }
        let Some(obj) = self.objects.resolve_mut(&pair.rider) else {
            return Ok(());
        };
        obj.set_ai_state(
            next_state,
            self.timing.frame,
            &mut crate::game_logic::ObjectAudio::queue(&mut self.queued_audio_events),
        );
        obj.set_status_moving(false);
        // C++ GarrisonContain::onContaining TheInGameUI->deselectDrawable.
        if container_is_structure {
            obj.deselect();
        }
        if shared {
            self.play_container_load_sound(container_id, effects);
        }
        self.admit_object_drawable_deselection(object_id);

        if !matches!(entry.pool, SeatPool::Tunnel(_)) && !container_is_heal_contain {
            self.notify_boarding(entry, occupant_owner, effects)?;
        }
        // Unauthored hulls still use their original refresh route.
        if !transport_callback && !container_is_structure {
            self.refresh_battle_bus_armed_riders_weapon_set(container_id);
        }
        Ok(())
    }

    fn notify_boarding(
        &mut self,
        entry: Boarding,
        occupant_owner: Option<u32>,
        effects: &mut ScriptPresentationEffects<'_>,
    ) -> GameLogicResult<()> {
        let Boarding {
            rider: object_id,
            carrier: container_id,
            ..
        } = entry;
        if entry.is_structure {
            self.notify_garrison_entry(
                container_id,
                object_id,
                SelectionOwner::AtArrival(occupant_owner),
                effects,
            )?;
        } else {
            match entry.role {
                TransportRole::Bunker => self.record_overlord_bunker_enter(),
                TransportRole::BattleBus => self.record_battle_bus_load(),
                TransportRole::Technical => {}
                TransportRole::CombatCycle => self.refresh_combat_cycle_rider_weapon(container_id),
                TransportRole::Chinook => self.record_combat_chinook_load(),
                TransportRole::ListeningOutpost => self.record_listening_outpost_load(),
                TransportRole::TroopCrawler => self.record_troop_crawler_load(),
                TransportRole::Ordinary => self.record_transport_load(),
            }
        }
        Ok(())
    }
}
