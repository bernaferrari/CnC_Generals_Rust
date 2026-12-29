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

impl GameLogic {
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
            && self
                .objects
                .get(&container_id)
                .is_some_and(|dock| dock.thing().template.docking.dock_kind == DockKind::RailedTransport)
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
            let should_repath = self.objects.lookup(&object_id).is_some_and(|pilot| {
                if pilot.motion.blocking.ignored_obstacle_id != Some(container_id) {
                    return true;
                }
                if pilot.motion.navigation.waiting_for_path {
                    return false;
                }
                const MIN_REPATH_FRAMES: u32 = 10;
                let goal_moved = self.timing.frame.saturating_sub(pilot.motion.navigation.path_timestamp)
                    > MIN_REPATH_FRAMES
                    && pilot.motion.navigation.requested_destination.is_none_or(|previous| {
                        !crate::game_logic::is_same_position_residual(
                            pilot_pos,
                            previous,
                            vehicle_pos,
                        )
                    });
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
        let (pilot_team, pilot_owner_player_id, pilot_level) =
            (pilot.team, pilot.owner_player_id, pilot.veterancy.experience.level);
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
        self.special_ops.unit_abilities.usa_pilot.record_recrew(transferred);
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
                && self
                    .objects
                    .get(&object_id)
                    .is_some_and(|rider| rider.display.visual_object_generation == reference.generation)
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
                || self.economy.infrastructure.tunnel_network.player_holding_unit(object_id).is_some()
                || self.economy.infrastructure.cave_system.index_holding_unit(object_id).is_some())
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
        let pool = if carrier.is_tunnel_network_style_container() {
            SeatPool::Tunnel(crate::game_logic::host_tunnel_network::tunnel_system_key(
                carrier.owner_player_id,
                carrier.team,
            ))
        } else if carrier.is_cave_style_container() {
            SeatPool::Cave(carrier.transit.passengers.cave_index)
        } else {
            SeatPool::Local
        };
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
            .transit.contained_by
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
        Ok(match entry.pool {
            SeatPool::Tunnel(player) => self.economy.infrastructure.tunnel_network.has_capacity(player),
            SeatPool::Cave(index) => self.economy.infrastructure.cave_system.has_capacity(index),
            SeatPool::Local => {
                self.kick_other_controller_occupants_for_enter_with_effects(
                    entry.carrier,
                    entry.rider,
                    effects,
                )?;
                entry.already_aboard
                    || entry.space
                    || self.objects.get(&entry.carrier).is_some_and(|c| {
                        c.has_capacity_for(1) || c.contained_unit_ids().contains(&entry.rider)
                    })
            }
        })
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
            let birth = self
                .objects
                .get(&object_id)
                .map(|object| object.display.visual_object_generation);
            let entered = if container_has_unit {
                true
            } else {
                self.railed_add_contained_with_effects(container_id, object_id, effects)
                    .map_err(generals_sim::GameLogicError::Configuration)?
            };
            if entered {
                if let Some(object) = self
                    .objects
                    .get_mut(&object_id)
                    .filter(|object| Some(object.display.visual_object_generation) == birth)
                {
                    object.stop_moving(&mut crate::game_logic::ObjectAudio::queue(
                        &mut self.queued_audio_events,
                    ));
                    object.set_status_attacking(false);
                    object.targeting.target_location = None;
                    object.set_status_force_attack(false);
                    object.targeting.target = Some(container_id);
                    object.set_ai_state(
                        AIState::Docked,
                        self.timing.frame,
                        &mut crate::game_logic::ObjectAudio::queue(&mut self.queued_audio_events),
                    );
                    object.set_status_moving(false);
                }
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
        let Some(team) = self.objects.get(&object_id).map(|o| o.team) else {
            return Ok(());
        };
        let shared = !matches!(entry.pool, SeatPool::Local);
        // GarrisonContain's later onContaining callback changes
        // the building to the first rider's receiving default
        // Team. Validate that required destination before the
        // irreversible roster/contained-by transition below.
        if container_is_structure {
            self.validate_garrison_owner_team_transfer(container_id, object_id)?;
        }

        let entered = if container_has_unit {
            true
        } else {
            self.objects
                .get_mut(&container_id)
                .map(|container| {
                    if shared {
                        container.add_shared_tracker_occupant(object_id)
                    } else {
                        container.add_occupant(object_id)
                    }
                })
                .unwrap_or(false)
        };
        if !entered {
            return Ok(());
        }

        // Reserve the shared seat before making any world-membership or
        // presentation changes. Undo local admission on either refusal.
        let (accepted, capture) = match entry.pool {
            SeatPool::Local => (true, None),
            SeatPool::Tunnel(player) => (
                self.economy.infrastructure.tunnel_network
                    .record_enter(player, object_id, container_id),
                None,
            ),
            SeatPool::Cave(idx) => {
                let (ok, ev) = self
                    .economy.infrastructure.cave_system
                    .record_enter(idx, object_id, container_id, team);
                (ok, Some((idx, ev)))
            }
        };
        if !accepted {
            if let Some(container) = self.objects.get_mut(&container_id) {
                container.remove_occupant_with_partition_owner(
                    object_id,
                    &mut self.events.ownership_events,
                    &mut self.partition_manager,
                );
            }

            self.stop_entry(object_id);
            return Ok(());
        }
        self.finish_boarding(entry, capture, effects)
    }

    fn finish_boarding(
        &mut self,
        entry: Boarding,
        cave_capture: Option<(i32, generals_sim::cave::CaveCaptureEvent)>,
        effects: &mut ScriptPresentationEffects<'_>,
    ) -> GameLogicResult<()> {
        let Boarding {
            rider: object_id,
            carrier: container_id,
            position: container_pos,
            is_structure: container_is_structure,
            ..
        } = entry;
        let shared = !matches!(entry.pool, SeatPool::Local);
        let tree_move_frame = self.timing.frame;
        self.stamp_player_who_entered(container_id, object_id);
        if !shared {
            self.play_container_enter_sound(container_id, effects);
        }

        let container_is_heal_contain = self
            .objects
            .get(&container_id)
            .is_some_and(|c| c.thing().template.transport.contain_module.kind.is_heal_contain());
        self.economy.infrastructure.tunnel_network
            .stamp_contained_by_frame(object_id, self.timing.frame);

        let enclosing_garrison = self
            .objects
            .get(&container_id)
            .map(|c| c.is_enclosing_garrison_container())
            .unwrap_or(true);
        let transport_callback = self.uses_owned_transport_contain_callback(container_id);
        let container_birth = (transport_callback || shared)
            .then(|| {
                self.objects
                    .get(&container_id)
                    .map(|c| c.display.visual_object_generation)
            })
            .flatten();
        if (transport_callback || shared) && container_birth.is_none() {
            return Ok(());
        }
        let epoch = self.view.visual_world_epoch;
        let occupant_owner = self.objects.get(&object_id).and_then(|o| o.owner_player_id);
        if let Some(obj) = self.objects.get_mut(&object_id) {
            obj.stop_moving(&mut crate::game_logic::ObjectAudio::queue(
                &mut self.queued_audio_events,
            ));
            obj.set_status_attacking(false);
            obj.targeting.target_location = None;
            obj.set_status_force_attack(false);
            obj.targeting.target = Some(container_id);
            let containment_actor_id = obj.id;
            let callback_birth = container_birth.filter(|_| obj.transit.contained_by != Some(container_id));
            if callback_birth.is_some() {
                if enclosing_garrison {
                    self.change_owned_containment_world_membership_with_track_effects(
                        containment_actor_id,
                        false,
                        effects,
                    );
                }
            } else {
                self.set_owned_containment_with_track_effects(
                    containment_actor_id,
                    container_id,
                    enclosing_garrison,
                    effects,
                );
            }
            // C++ onContaining snaps enclosing occupants to the building
            // origin. Fire Base (IsEnclosingContainer=No) stays at stations.
            if enclosing_garrison || !container_is_structure {
                if !self.set_owned_object_position_with_effects(
                    containment_actor_id,
                    container_pos,
                    tree_move_frame,
                    effects,
                ) {
                    return Ok(());
                }
            }
            if let Some(container_birth) = callback_birth {
                // OpenContain redeploys before the module's onContaining.
                // Object::onContainedBy publishes the reference afterwards.
                if !self.spawn_identity_matches(container_id, container_birth, epoch) {
                    return Ok(());
                }
                let admitted = if shared {
                    self.apply_shared_contain_on_enter(
                        container_id,
                        object_id,
                        cave_capture,
                        effects,
                    )?
                } else {
                    self.apply_owned_transport_contain_on_enter(container_id, object_id, effects)
                };
                if !admitted {
                    return Ok(());
                }
                let Some(object) = self.objects.get_mut(&object_id) else {
                    return Ok(());
                };
                object.finish_containment_reference_with_partition_owner(
                    Some(container_id),
                    enclosing_garrison,
                    &mut self.partition_manager,
                );
            }
            let Some(obj) = self.objects.get_mut(&containment_actor_id) else {
                return Ok(());
            };
            let next_state = if container_is_heal_contain || shared {
                // C++ HealContain / TunnelContain::isGarrisonable is FALSE.
                // Tunnel occupants are DISABLED_HELD and never shoot out
                // of an entrance (OpenContain PassengersAllowedToFire default).
                AIState::Docked
            } else if container_is_structure {
                AIState::Garrisoned
            } else {
                AIState::Docked
            };
            {}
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
            self.record_garrison_enter();
            self.apply_garrison_contain_on_enter_with_effects(container_id, object_id, effects)?;
            if let Some(pid) = occupant_owner {
                if let Some(player) = self.roster.players.get_mut(&pid) {
                    player.selected_objects.retain(|id| *id != object_id);
                }
            }
            self.admit_local_drawable_deselected(object_id);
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
