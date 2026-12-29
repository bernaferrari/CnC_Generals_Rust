//! Container evacuation, rappel and garrison eject flows.

use super::*;
use generals_game_domain::math::PortableMath as _;

#[derive(Clone, Copy, PartialEq, Eq)]
enum PassengerSource {
    Local,
    Cave,
    Tunnel,
}

enum UnloadChannel {
    CombatChinook,
    BattleBus,
    TroopCrawler,
    Transport,
}

/// The exit geometry and transport type are fixed at the start of a flight
/// evacuation. Each passenger's identity is rechecked after callbacks.
struct FlightUnload<'a> {
    carrier: &'a ActorHandle,
    source: PassengerSource,
    channel: UnloadChannel,
    door: Option<garrison_exit::GarrisonDoor>,
}

impl FlightUnload<'_> {
    fn record(&self, world: &mut GameLogic) {
        // Redirection, unlike the hull type, can change during an exit.
        if world
            .objects
            .resolve(self.carrier)
            .and_then(|object| object.transit.contained_by)
            .is_some_and(|outer| world.redirected_containment_owner(outer) == self.carrier.id())
        {
            world.record_overlord_bunker_exit();
            return;
        }
        match self.channel {
            UnloadChannel::CombatChinook => world.record_combat_chinook_unload(),
            UnloadChannel::BattleBus => world.record_battle_bus_unload(),
            UnloadChannel::TroopCrawler => world.record_troop_crawler_unload(),
            UnloadChannel::Transport => world.record_transport_unload(),
        }
    }
}

impl GameLogic {
    pub(crate) fn flush_pending_garrison_really_damaged_ejects_with_effects(
        &mut self,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        let ids: Vec<ObjectId> = self
            .objects
            .registered()
            .filter(|(_, obj)| obj.status.passengers.garrison_really_damaged_eject)
            .map(|(id, _)| *id)
            .collect();
        for id in ids {
            if let Some(obj) = self.objects.get_mut(&id) {
                let _ = obj.take_pending_garrison_really_damaged_eject();
            }
            self.evacuate_container_now_with_effects(id, false, presentation_effects)?;
        }
        Ok(())
    }

    /// Issue passenger exit orders on arrival. The movement command owns
    /// the return trip when `and_exit` was requested.
    pub fn evacuate_container_now(
        &mut self,
        container_id: ObjectId,
        and_exit: bool,
    ) -> generals_sim::GameLogicResult<bool> {
        self.with_own_services_mut(|this| {
            this.evacuate_container_now_with_effects(
                container_id,
                and_exit,
                &mut crate::game_logic::ScriptPresentationEffects::default(),
            )
        })
    }

    pub(crate) fn evacuate_container_now_with_effects(
        &mut self,
        container_id: ObjectId,
        and_exit: bool,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<bool> {
        if and_exit
            && !self.host_object(container_id).is_some_and(|object| {
                object.aircraft.chinook_ai.is_some() || object.transport_movement().state.is_some()
            })
        {
            // Return/delete needs the origin recorded by the actual command.
            // An arbitrary contain call cannot invent that state or a death.
            return Ok(false);
        }
        let effective = self.redirected_containment_owner(container_id);
        let redirected = effective != container_id;
        if redirected
            && !self
                .host_object(container_id)
                .is_some_and(|outer| outer.is_alive() && !outer.is_subdued_disabled())
        {
            return Ok(false);
        }
        let ordered =
            self.order_evacuation(effective, and_exit && !redirected, presentation_effects)?;
        if redirected
            && and_exit
            && self
                .host_object(effective)
                .is_some_and(|c| c.contained_unit_ids().is_empty())
        {
            self.finish_transport_return_phase_with_effects(container_id, presentation_effects)?;
        }
        Ok(ordered)
    }

    fn order_evacuation(
        &mut self,
        container_id: ObjectId,
        and_exit: bool,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<bool> {
        let Some(container) = self.objects.get(&container_id) else {
            return Ok(false);
        };
        // DISABLED_SUBDUED holds the doors shut during a Microwave attack.
        if !container.is_alive() || container.is_subdued_disabled() {
            return Ok(false);
        }
        let combat_drop = container.is_combat_chinook_style_container()
            && container.aircraft.chinook_ai.is_some();
        self.mark_all_passengers_detected(container_id);
        if combat_drop {
            use generals_sim::chinook::ChinookFlightEntry;
            let mut entry = ChinookFlightEntry::None;
            if let Some(c) = self.objects.get_mut(&container_id) {
                let p = c.get_position();
                if let Some(ai) = c.aircraft.chinook_ai.as_mut() {
                    ai.pos = [p.x, p.z, p.y];
                    entry = ai.arrive_for_combat_drop();
                }
            }
            self.apply_chinook_flight_entry(container_id, entry, presentation_effects)?;
            let doing_drop = self.objects.get(&container_id).is_some_and(|c| {
                c.aircraft.chinook_ai.as_ref().is_some_and(|ai| {
                    ai.flight_status == generals_sim::chinook::ChinookFlightStatus::DoingCombatDrop
                })
            });
            if doing_drop {
                return self.combat_drop_rappel_unload(
                    container_id,
                    and_exit,
                    presentation_effects,
                );
            }
        }

        // Ordinary passengers enter AI_EXIT. Their own updates wait for
        // landing, reserve a door and enforce its exit delay.
        let ordered = self.order_owned_passengers_to_exit_with_effects(
            container_id,
            false,
            crate::game_logic::host_command_button_hunt::HUNT_CMD_FROM_AI,
            presentation_effects,
        );
        if let Some(container) = self.objects.get_mut(&container_id) {
            container
                .unit_ai_runtime
                .update_transport_movement(|movement| {
                    movement.pending_evacuate = false;
                    movement.pending_stream = false;
                });
        }
        Ok(ordered)
    }

    /// ChinookEvacuateState::onEnter runs removeAllContained(FALSE)
    /// immediately, even when an ordinary passenger exit would be busy.
    pub(in super::super::super) fn evacuate_chinook_flight_with_effects(
        &mut self,
        container_id: ObjectId,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<bool> {
        use generals_sim::chinook::ChinookAiState;
        let Some(container) = self.objects.get(&container_id) else {
            return Ok(false);
        };
        if !container.is_alive()
            || !container.aircraft.chinook_ai.as_ref().is_some_and(|ai| {
                matches!(
                    ai.state,
                    ChinookAiState::EvacAndTakeoff | ChinookAiState::EvacAndExit
                )
            })
        {
            return Ok(false);
        }

        let Some(carrier) = self.objects.handle(container_id) else {
            return Ok(false);
        };
        let passengers = self.contained_units_at(container);
        let had_passengers = !passengers.is_empty();
        if had_passengers {
            let unload = FlightUnload {
                carrier: &carrier,
                source: if container.is_cave_style_container() {
                    PassengerSource::Cave
                } else if container.is_tunnel_network_style_container() {
                    PassengerSource::Tunnel
                } else {
                    PassengerSource::Local
                },
                channel: if container.is_combat_chinook_style_container() {
                    UnloadChannel::CombatChinook
                } else if container.is_battle_bus_style_container() {
                    UnloadChannel::BattleBus
                } else if container.is_troop_crawler_style_container() {
                    UnloadChannel::TroopCrawler
                } else {
                    UnloadChannel::Transport
                },
                door: container
                    .is_garrison_contain()
                    .then(|| self.garrison_door(container)),
            };
            self.unload_flight_passengers(&unload, passengers, effects)?;
        }
        let Some(container) = self.objects.resolve_mut(&carrier) else {
            return Ok(false);
        };
        container
            .unit_ai_runtime
            .update_transport_movement(|movement| {
                movement.pending_evacuate = false;
                movement.pending_exit = false;
                movement.pending_stream = false;
            });
        if had_passengers && let Some(ai) = container.aircraft.chinook_ai.as_mut() {
            ai.contained_count = 0;
            ai.wanting_enter_or_exit = false;
        }
        let empty = container.contained_unit_ids().is_empty();
        if empty {
            self.activate_leftover_team_for_host_object_with_effects(container_id, effects);
        }
        Ok(empty)
    }

    fn unload_flight_passengers(
        &mut self,
        unload: &FlightUnload<'_>,
        passengers: Vec<ObjectId>,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        let container_id = unload.carrier.id();
        // Keep original indices for side-door placement. An earlier rider's FX
        // can destroy a later rider and create a new object with the same ID.
        let roster: Vec<_> = passengers
            .into_iter()
            .enumerate()
            .filter_map(|(index, id)| self.objects.handle(id).map(|rider| (index, rider)))
            .collect();
        let mut packing_hackers = Vec::new();
        for (index, actor) in roster {
            let pid = actor.id();
            if self.objects.resolve(unload.carrier).is_none() {
                return Ok(());
            }
            if self.objects.resolve(&actor).is_none() {
                continue;
            }
            let released = match unload.source {
                PassengerSource::Cave => {
                    self.exit_cave_unit_with_effects(pid, container_id, effects)?
                }
                PassengerSource::Tunnel => {
                    self.exit_tunnel_network_unit_with_effects(pid, container_id, effects)
                }
                PassengerSource::Local => {
                    self.remove_owned_occupant_with_bonus_callback(container_id, pid, effects);
                    true
                }
            };
            if self.objects.resolve(unload.carrier).is_none() {
                return Ok(());
            }
            if !released || self.objects.resolve(&actor).is_none() {
                continue;
            }
            if unload.source == PassengerSource::Local {
                self.release_enclosed_object(pid);
            }
            let Some(rider) = self.objects.resolve_mut(&actor) else {
                continue;
            };
            rider.targeting.target = None;

            let path = unload
                .door
                .as_ref()
                .map(|door| door.path(pid, index, self.timing.frame));
            if let Some(path) = &path {
                if !self.place_garrison_rider(&actor, unload.carrier, path, effects) {
                    continue;
                }
                // Burst movement precedes onRemoving. Side exits adjust their
                // destination after the rider has been placed and stamped.
                if !path.side {
                    self.walk_garrison_path(pid, path.end, effects);
                }
            }
            let walk_transport = path.is_none() && unload.source == PassengerSource::Local;
            let Some(rider) = self.objects.resolve_mut(&actor) else {
                continue;
            };
            if !walk_transport {
                rider.stamp_safe_occlusion_frame(self.timing.frame);
            }
            if rider
                .thing()
                .template
                .powers
                .hack_internet_ai_update
                .is_some()
            {
                packing_hackers.push(actor.clone());
            }
            if let Some(mut path) = path {
                if path.side {
                    let _ = self.adjust_to_possible_destination(pid, &mut path.end);
                    self.walk_garrison_path(pid, path.end, effects);
                }
                self.register_garrison_exit_path(pid);
            } else {
                self.resolve_installed_path_layers(pid);
            }
            if walk_transport {
                self.walk_unit_via_open_contain_exit_with_effects(pid, container_id, effects);
                if self.objects.resolve(unload.carrier).is_none() {
                    return Ok(());
                }
                if self.objects.resolve(&actor).is_none() {
                    continue;
                }
            }
            unload.record(self);
        }
        if self.objects.resolve(unload.carrier).is_none() {
            return Ok(());
        }
        if unload.door.is_some() {
            self.recalc_garrison_apparent_controller_with_effects(container_id, effects)?;
        } else {
            self.refresh_battle_bus_armed_riders_weapon_set(container_id);
        }
        for actor in packing_hackers {
            if self.objects.resolve(&actor).is_some() {
                self.economy.income.hacker_income.stop_hacking(actor.id());
            }
        }
        Ok(())
    }

    /// C++ `ChinookCombatDropState::update`: rope delay + `aiRappelInto` at `m_rappelSpeed`.
    pub(super) fn combat_drop_rappel_unload(
        &mut self,
        container_id: ObjectId,
        and_exit: bool,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<bool> {
        let now = self.timing.frame;
        let Some(container) = self.objects.get(&container_id).filter(|c| c.is_alive()) else {
            return Ok(false);
        };
        let hover = container.get_position();
        let rappeller = container.contained_unit_ids().iter().copied().find(|pid| {
            self.objects.get(pid).is_some_and(|p| {
                generals_sim::chinook::ChinookAi::passenger_kind_can_rappel(
                    p.is_kind_of(KindOf::Infantry),
                )
            })
        });
        let Some(pid) = rappeller else {
            use generals_sim::chinook::ChinookFlightEntry;
            let mut entry = ChinookFlightEntry::None;
            if let Some(c) = self.objects.get_mut(&container_id) {
                let remaining = c.contained_unit_ids().len() as u32;
                if let Some(ai) = c.aircraft.chinook_ai.as_mut() {
                    ai.finish_combat_drop();
                    ai.contained_count = remaining;
                    ai.wanting_enter_or_exit = remaining > 0;
                    if remaining > 0 {
                        entry = ai.tick_idle_auto_land();
                    }
                }
                c.unit_ai_runtime.update_transport_movement(|movement| {
                    movement.pending_evacuate = remaining > 0;
                    movement.pending_exit = and_exit && remaining == 0;
                });
            }
            self.apply_chinook_flight_entry(container_id, entry, presentation_effects)?;
            return Ok(false);
        };
        let can_release = self.objects.get(&container_id).is_some_and(|c| {
            c.aircraft.chinook_ai
                .as_ref()
                .is_some_and(|ai| ai.can_release_rappeller(now))
        });
        if !can_release {
            if let Some(c) = self.objects.get_mut(&container_id) {
                c.unit_ai_runtime.update_transport_movement(|movement| {
                    movement.pending_evacuate = true;
                    movement.pending_exit = and_exit;
                });
            }
            return Ok(false);
        }
        let rappel_speed = self
            .objects
            .get(&container_id)
            .and_then(|c| c.aircraft.chinook_ai.as_ref())
            .map(|ai| ai.apply_rappel_speed())
            .unwrap_or(generals_sim::chinook::DEFAULT_RAPPEL_SPEED);
        // C++ `aiRappelInto(getMachineGoalObject(), *getMachineGoalPosition())`.
        let drop_target = self.objects.get(&container_id).and_then(|c| {
            c.targeting.target.or_else(|| {
                c.aircraft.chinook_ai
                    .as_ref()
                    .and_then(|ai| ai.combat_drop_target)
                    .map(ObjectId)
            })
        });
        let (target_is_bldg, dest_y) = self.combat_drop_rappel_dest(hover, drop_target);

        self.remove_owned_occupant_with_bonus_callback(container_id, pid, presentation_effects);
        if let Some(p) = self.objects.get_mut(&pid) {
            let containment_actor_id = p.id;
            self.release_enclosed_object(containment_actor_id);
            let p = self
                .objects
                .get_mut(&containment_actor_id)
                .expect("containment operation preserves this birth");
            p.targeting.target = drop_target;
            let _ = p;
            if !self.set_owned_object_position_with_effects(pid, hover, self.timing.frame, presentation_effects) {
                return Ok(false);
            }
            let Some(p) = self.objects.get_mut(&pid) else { return Ok(false) };
            let dest = glam::Vec3::new(hover.x, dest_y, hover.z);
            p.movement.clear_path();
            p.movement.target_position = Some(dest);
            p.movement.max_speed = rappel_speed;
            p.begin_rappel(dest_y, target_is_bldg, drop_target);
            p.set_ai_state(
                AIState::Moving,
                self.timing.frame,
                &mut crate::game_logic::ObjectAudio::queue(&mut self.queued_audio_events),
            );
            p.status.moving = true;
        }
        self.record_transport_unload();
        let more = self.objects.get(&container_id).is_some_and(|c| {
            c.contained_unit_ids().iter().any(|id| {
                self.objects.get(id).is_some_and(|p| {
                    generals_sim::chinook::ChinookAi::passenger_kind_can_rappel(
                        p.is_kind_of(KindOf::Infantry),
                    )
                })
            })
        });
        if let Some(c) = self.objects.get_mut(&container_id) {
            let remaining = c.contained_unit_ids().len() as u32;
            if let Some(ai) = c.aircraft.chinook_ai.as_mut() {
                ai.on_rappeller_released(now);
                ai.contained_count = remaining;
            }
            // Stay pending so the next evac call finishes DO_COMBAT_DROP.
            c.unit_ai_runtime.update_transport_movement(|movement| {
                movement.pending_evacuate = true;
                movement.pending_exit = and_exit && !more;
            });
        }

        Ok(true)
    }

    /// C++ `AIRappelState::onEnter` dest Z: layer height, plus structure roof.
    pub(super) fn combat_drop_rappel_dest(
        &self,
        hover: glam::Vec3,
        drop_target: Option<ObjectId>,
    ) -> (bool, f32) {
        let layer_y = self.terrain_height_at(hover).unwrap_or(0.0);
        let Some(tid) = drop_target else {
            return (false, layer_y);
        };
        let Some(bldg) = self.objects.get(&tid) else {
            return (false, layer_y);
        };
        if !bldg.is_alive() || !bldg.is_kind_of(KindOf::Structure) {
            return (false, layer_y);
        }
        let roof = (*bldg.geometry_info()).max_height_above_position();
        (true, layer_y + roof)
    }

    #[cfg(test)]
    /// C++ `AIRappelState::update`: descend at rappel rate, then kill-2 / addToContain.
    pub(crate) fn tick_rappel_into(&mut self, pid: ObjectId) -> generals_sim::GameLogicResult<()> {
        self.with_own_services_mut(|this| {
            this.tick_rappel_into_with_effects(
                pid,
                &mut crate::game_logic::ScriptPresentationEffects::default(),
            )
        })
    }

    pub(crate) fn tick_rappel_into_with_effects(
        &mut self,
        pid: ObjectId,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        let Some(obj) = self.objects.get(&pid) else {
            return Ok(());
        };
        let Some(rappel) = obj.status.rappel.as_deref().filter(|_| obj.is_alive()) else {
            return Ok(());
        };
        let mut target_is_bldg = rappel.target_is_bldg;
        let mut dest_y = rappel.dest_y;
        let target_id = rappel.target;
        let pos = obj.get_position();
        let speed = obj.movement.max_speed;
        if target_is_bldg {
            let gone = target_id
                .map(|id| {
                    self.objects
                        .get(&id)
                        .map_or(true, |b| !b.is_alive() || !b.is_kind_of(KindOf::Structure))
                })
                .unwrap_or(true);
            if gone {
                target_is_bldg = false;
                dest_y = self.terrain_height_at(pos).unwrap_or(0.0);
            }
        }
        if !target_is_bldg {
            dest_y = self.terrain_height_at(pos).unwrap_or(dest_y);
        }
        let sink = speed * LOGIC_FRAME_TIMESTEP;
        let mut new_y = pos.y - sink;
        let arrived = new_y <= dest_y;
        if arrived {
            new_y = dest_y;
        }
        if let Some(obj) = self.objects.get_mut(&pid) {
            let mut p = obj.get_position();
            p.y = new_y;
            let _ = obj;
            if !self.set_owned_object_position_with_effects(pid, p, self.timing.frame, presentation_effects) {
                return Ok(());
            }
            let Some(obj) = self.objects.get_mut(&pid) else { return Ok(()) };
            obj.set_physical_velocity(glam::Vec3::new(0.0, -speed, 0.0));
            if let Some(rappel) = obj.status.rappel.as_deref_mut() {
                rappel.target_is_bldg = target_is_bldg;
                rappel.dest_y = dest_y;
            }
            if arrived {
                obj.clear_rappel();
                obj.stop_moving(&mut crate::game_logic::ObjectAudio::queue(
                    &mut self.queued_audio_events,
                ));
            }
        }
        if arrived && target_is_bldg {
            if let Some(tid) = target_id {
                self.rappel_arrive_at_building_with_effects(pid, tid, presentation_effects)?;
            }
        }
        Ok(())
    }

    /// C++ `AIRappelState::update` arrival: kill up to 2, else addToContain / scatter.
    pub(super) fn rappel_arrive_at_building_with_effects(
        &mut self,
        pid: ObjectId,
        bldg_id: ObjectId,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        let Some(bldg) = self.objects.get(&bldg_id) else {
            return Ok(());
        };
        if !bldg.is_alive() {
            return Ok(());
        }
        const MAX_TO_KILL: i32 = 2;
        let num_killed = self.kill_enemies_in_container_with_effects(
            pid,
            bldg_id,
            MAX_TO_KILL,
            presentation_effects,
        )?;
        // C++ AIStates.cpp:561-564: getPerUnitFX(CombatDropKillFX) on the
        // rappeller, FXList::doFXObj on the building, even if the rappeller dies.
        if num_killed > 0 {
            if let Some(fx) = self.objects.get(&pid).and_then(|p| {
                crate::game_logic::host_combat_chinook::combat_drop_kill_fx_name(
                    &p.identity.template_name,
                )
            }) {
                let _ = self.dispatch_fx_list_at_host_object_with_effects(
                    &fx,
                    bldg_id,
                    None,
                    presentation_effects,
                );
            }
        }
        if num_killed == MAX_TO_KILL {
            self.apply_owned_kill_with_effects(
                pid,
                DamageType::Unresistable,
                crate::game_logic::host_usa_pilot::HostDeathType::Normal,
                presentation_effects,
            )?;
            return Ok(());
        }
        let can_enter = self.objects.get(&bldg_id).is_some_and(|b| {
            b.is_alive()
                && b.can_contain()
                && b.has_capacity_for(1)
                && b.garrison_container_accepts_entry()
        });
        if can_enter {
            self.rappel_add_to_contain_with_effects(pid, bldg_id, presentation_effects)?;
        } else {
            self.rappel_scatter_at_building(pid, bldg_id, presentation_effects);
        }
        Ok(())
    }

    pub(super) fn kill_enemies_in_container_with_effects(
        &mut self,
        killer_id: ObjectId,
        bldg_id: ObjectId,
        max_to_kill: i32,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<i32> {
        let mut num_killed = 0;
        while num_killed < max_to_kill {
            let occupants = self
                .objects
                .get(&bldg_id)
                .map(|b| b.contained_unit_ids())
                .unwrap_or_default();
            let Some(&enemy_id) = occupants.iter().find(|&&id| {
                self.objects.get(&id).is_some_and(|e| {
                    e.is_alive()
                        && self.objects.get(&killer_id).is_some_and(|killer| {
                            self.object_relationship(killer, e)
                                == game_engine::common::game_common::Relationship::Enemies
                        })
                })
            }) else {
                break;
            };
            let enemy_birth = self.objects.get(&enemy_id).map(|object| object.display.visual_object_generation);
            if self.objects.get(&bldg_id).is_some_and(|container| {
                container.thing().template.transport.contain_module.kind == crate::game_logic::ContainModuleKind::RailedTransport
            }) {
                if !self.railed_remove_contained_with_effects(bldg_id, enemy_id, presentation_effects)
                    .map_err(generals_sim::GameLogicError::Configuration)?
                {
                    break;
                }
            } else {
            self.remove_owned_occupant_with_bonus_callback(bldg_id, enemy_id, presentation_effects);
            if let Some(e) = self.objects.get_mut(&enemy_id) {
                let containment_actor_id = e.id;
                self.release_enclosed_object(containment_actor_id);
                let e = self
                    .objects
                    .get_mut(&containment_actor_id)
                    .expect("containment operation preserves this birth");
            }
            }
            if !self.objects.get(&enemy_id).is_some_and(|object| Some(object.display.visual_object_generation) == enemy_birth) {
                continue;
            }
            // CPP AIStates.cpp435 scores while the enemy is still alive,
            // before the receiving Body/onDie continuation can change it.
            self.score_the_kill_experience(killer_id, enemy_id);
            self.apply_owned_kill_with_effects(
                enemy_id,
                DamageType::Unresistable,
                crate::game_logic::host_usa_pilot::HostDeathType::Normal,
                presentation_effects,
            )?;
            num_killed += 1;
        }
        Ok(num_killed)
    }

    /// C++ `bldg->getContain()->addToContain(obj)` + garrison onContaining.
    pub(super) fn rappel_add_to_contain_with_effects(
        &mut self,
        pid: ObjectId,
        bldg_id: ObjectId,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        // C++ OpenContain::addToContain checkAndDetonateBoobyTrap(rider).
        if self.should_cancel_containment_after_booby_trap_with_effects(
            bldg_id,
            pid,
            presentation_effects,
        )? {
            return Ok(());
        }
        let Some(rider) = self.objects.get(&pid) else { return Ok(()) };
        if rider.transit.contained_by.is_some() {
            return Ok(());
        }
        let rider_birth = rider.display.visual_object_generation;
        let Some(container) = self.objects.get(&bldg_id) else { return Ok(()) };
        let container_birth = container.display.visual_object_generation;
        let container_pos = container.get_position();
        let enclosing = container.is_enclosing_garrison_container();
        let garrison = container.is_garrison_contain();
        let epoch = self.view.visual_world_epoch;
        self.validate_garrison_owner_team_transfer(bldg_id, pid)?;
        let entered = self
            .objects
            .get_mut(&bldg_id)
            .map(|b| b.add_occupant(pid))
            .unwrap_or(false);
        if !entered {
            self.rappel_scatter_at_building(pid, bldg_id, presentation_effects);
            return Ok(());
        }
        if let Some(obj) = self.objects.get_mut(&pid) {
            obj.stop_moving(&mut crate::game_logic::ObjectAudio::queue(
                &mut self.queued_audio_events,
            ));
            obj.targeting.target = Some(bldg_id);
        }
        self.stamp_player_who_entered(bldg_id, pid);
        if enclosing {
            self.change_owned_containment_world_membership_with_track_effects(
                pid, false, presentation_effects,
            );
        }
        self.play_container_on_containing_sound(bldg_id, presentation_effects);
        if garrison {
            // onContaining holds the rider before the enclosing position
            // update, so the pathfinder removes the rider from its old cell.
            self.apply_garrison_contain_on_enter_at(
                bldg_id, pid, enclosing.then_some(container_pos), presentation_effects,
            )?;
        } else if enclosing && !self.set_owned_object_position_with_effects(
            pid, container_pos, self.timing.frame, presentation_effects,
        ) {
            return Ok(());
        }
        if !self.spawn_identity_matches(bldg_id, container_birth, epoch)
            || !self.spawn_identity_matches(pid, rider_birth, epoch)
        {
            return Ok(());
        }
        if let Some(obj) = self.objects.get_mut(&pid) {
            obj.deselect();
            obj.finish_containment_reference_with_partition_owner(
                Some(bldg_id), enclosing, &mut self.partition_manager,
            );
            obj.set_ai_state(
                AIState::Garrisoned,
                self.timing.frame,
                &mut crate::game_logic::ObjectAudio::queue(&mut self.queued_audio_events),
            );
            obj.set_status_moving(false);
        }
        self.admit_object_drawable_deselection(pid);
        self.record_garrison_enter();
        // C++ OpenContain::addToContain doLoadSound.
        self.play_container_load_sound(bldg_id, presentation_effects);
        Ok(())
    }

    /// C++ full-building scatter + `aiFollowPath` (AIStates.cpp:581-613).
    pub(super) fn rappel_scatter_at_building(
        &mut self,
        pid: ObjectId,
        bldg_id: ObjectId,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) {
        let Some(bldg) = self.objects.get(&bldg_id) else {
            return;
        };
        let bldg_pos = bldg.get_position();
        let exit_angle = bldg.get_orientation();
        let bldg_r = (*bldg.geometry_info()).bounding_circle_radius();
        let pax_r = self
            .objects
            .get(&pid)
            .map(|p| (*p.geometry_info()).bounding_circle_radius())
            .unwrap_or(8.0);
        let offset = pax_r.min(bldg_r).max(1.0);
        let angle = std::f32::consts::PI + garrison_evac_rand(pid.0, 0.0, std::f32::consts::PI);
        let mut start = bldg_pos;
        start.x += offset * angle.p_cos();
        start.z += offset * angle.p_sin();
        start.y = self.terrain_height_at(start).unwrap_or(0.0);
        let mut end = start;
        end.z -= 20.0;
        end.y = self.terrain_height_at(end).unwrap_or(end.y);
        if let Some(obj) = self.objects.get_mut(&pid) {
            let _ = obj;
            if !self.set_owned_object_position_with_effects(pid, start, self.timing.frame, presentation_effects) {
                return;
            }
            let Some(obj) = self.objects.get_mut(&pid) else { return };
            obj.set_orientation_with_partition_owner(exit_angle, &mut self.partition_manager);
            obj.movement.set_path_coords(vec![start, end]);
            obj.movement.path_cursor = obj.movement.path.cursor_at_ordinal(1);
            obj.movement.target_position = Some(end);
            obj.motion.navigation.is_attack_path = false;
            obj.motion.navigation.is_exact_path = false;
            obj.refresh_follow_path_extra_distance();
            obj.set_ai_state(
                AIState::Moving,
                self.timing.frame,
                &mut crate::game_logic::ObjectAudio::queue(&mut self.queued_audio_events),
            );
            obj.status.moving = true;
        }
        self.resolve_installed_path_layers(pid);
    }
}
