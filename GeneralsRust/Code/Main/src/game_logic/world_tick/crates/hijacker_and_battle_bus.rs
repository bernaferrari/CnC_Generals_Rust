//! BattleBus slow-death landing/passenger damage and HijackerUpdate ride/eject/veterancy.
use super::*;

impl GameLogic {
    /// When an AI computer unit kills and a money crate is spawned nearby, notify.
    ///
    /// C++ CreateCrateDie: only PLAYER_COMPUTER killers get notifyCrate.

    /// C++ CreateCrateDie::onDie residual for host destruction processing.
    ///
    /// Uses victim template `create_crate_data` list + last_damage_source as killer.
    /// Spawns money crates and notifies computer killers.

    /// C++ SalvageCrateCollide::executeCrateBehavior.
    ///
    /// Priority: armor set → weapon set (chance) → level (chance) → money.
    /// Returns (kind label, money granted).

    /// C++ VeterancyCrateCollide::executeCrateBehavior (non-pilot AOE).
    ///
    /// Grants `levels` to picker and same-team allies within effect_range
    /// (0 range = picker only). Fail-closed: not full pilot goal-object gate.

    /// Heals all living objects owned by the picker player (C++ healAllObjects).

    /// C++ ShroudCrateCollide::executeCrateBehavior.
    ///
    /// Permanently reveals the map for the picker's player (PartitionManager
    /// revealMapForPlayer).

    /// C++ ScriptEngine::transferObjectName (host bridge).
    ///
    /// Moves a script-visible name from `from_id` to `to_id` via host name field
    /// + NamedObjectTracker when available.

    /// C++ `targetCanEject`: a target exposes any `EjectPilotDie` interface.
    ///
    /// Vehicle/hijack eligibility remains owned by the surrounding Hijacker
    /// flow.  This final predicate must not infer the interface from a USA
    /// vehicle basename, and OCL/death-filter support is deliberately not
    /// consulted: C++ asks only `getEjectPilotDieInterface()` here.
    pub fn vehicle_supports_hijacker_ride(&self, vehicle_id: ObjectId) -> bool {
        let Some(v) = self.objects.get(&vehicle_id) else {
            return false;
        };
        if !v.is_alive() || v.status.destroyed {
            return false;
        }
        v.thing()
            .template
            .destruction.eject_pilot_die
            .as_ref()
            .is_some_and(|metadata| metadata.has_eject_pilot_die_interface())
    }

    pub(crate) fn tick_battle_bus_slow_deaths_with_effects(
        &mut self,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        use crate::game_logic::combat::DamageType;
        use crate::game_logic::host_battle_bus::battle_bus_undeath_passenger_damage;

        let frame = self.timing.frame;

        // Snapshot bus state without overlapping borrows.
        let epoch = self.view.visual_world_epoch;
        let mut bus_snapshots = Vec::new();
        for (id, o) in self.objects.awake() {
            if !o.transit.passengers.is_battle_bus_transport {
                continue;
            }
            let Some(body) = o.condition.damage.battle_bus_body.as_ref() else {
                continue;
            };
            bus_snapshots.push((
                *id,
                o.display.visual_object_generation,
                body.pending_passenger_damage.then(|| o.transit.occupants.clone()),
                o.transit.occupants.len(),
            ));
        }

        let mut passenger_hits: Vec<(ObjectId, f32)> = Vec::new();
        for (bus_id, _, pending, _) in &bus_snapshots {
            let Some(occupants) = pending else { continue };
            if let Some(bus) = self.objects.get_mut(bus_id) {
                if let Some(body) = bus.condition.damage.battle_bus_body.as_mut() {
                    body.pending_passenger_damage = false;
                }
            }
            for pid in occupants {
                if let Some(p) = self.objects.get(pid) {
                    let dmg = battle_bus_undeath_passenger_damage(p.active_body_ledger.health.maximum.max(1.0));
                    passenger_hits.push((*pid, dmg));
                }
            }
            self.logistics.transports.battle_bus.record_undeath_detonate();
        }

        for (pid, dmg) in passenger_hits {
            if let Some(p) = self.objects.get_mut(&pid) {
                if p.is_alive() {
                    let _ = {
                        let owned_victim_id = p.id;
                        let owned_damage_type = DamageType::Explosive;
                        self.apply_settled_damage_owned_with_effects(
                            owned_victim_id,
                            dmg,
                            None,
                            owned_damage_type,
                            crate::game_logic::host_usa_pilot::HostDeathType::from_host_damage_type(
                                owned_damage_type,
                            ),
                            None,
                            presentation_effects,
                        )
                    };
                }
            }
        }

        let mut empty_kills = Vec::new();
        #[cfg(feature = "game_client")]
        let fx_player = self.local_player_id();
        for (bus_id, birth, _, passenger_count) in &bus_snapshots {
            if !self.spawn_identity_matches(*bus_id, *birth, epoch) {
                continue;
            }
            #[cfg(feature = "game_client")]
            let fx_operation_environment = self.observe_object_fx_environment();
            let Some(bus) = self.objects.get_mut(bus_id) else {
                continue;
            };
            let throw = bus.condition.damage.battle_bus_body.as_ref().and_then(|body| {
                if !body.is_in_first_death {
                    return None;
                }
                let pos = bus.get_position();
                let ground = bus.motion.surface.ground_height;
                let mut y = pos.y + body.throw_vz;
                let mut velocity = body.throw_vz - 0.5;
                if velocity < 0.0 && y <= ground {
                    y = ground;
                    velocity = 0.0;
                }
                Some((glam::Vec3::new(pos.x, y.max(ground), pos.z), velocity))
            });
            let _ = bus;
            if let Some((position, velocity)) = throw {
                if !self.set_owned_object_position_with_effects(*bus_id, position, frame, presentation_effects) {
                    continue;
                }
                if let Some(body) = self.objects.get_mut(bus_id).and_then(|bus| bus.condition.damage.battle_bus_body.as_mut()) {
                    body.throw_vz = velocity;
                }
            }
            let Some(bus) = self.objects.get_mut(bus_id) else { continue };
            #[cfg(feature = "game_client")]
            let (landed, empty_kill) = Self::with_object_fx_services(
                &mut self.view.session_view,
                &mut self.queued_audio_events,
                fx_player,
                self.services.world_services.shroud(),
                presentation_effects,
                &fx_operation_environment,
                self.services.world_services.terrain(),
                &self.pathfinding_system.grid,
                &self.timing.logic_random,
                |view| {
                    let result = bus.advance_battle_bus_landing(frame, *passenger_count);
                    if result.0 {
                        let fx = crate::game_logic::host_battle_bus::battle_bus_hit_ground_fx_name(&bus.identity.template_name);
                        Self::dispatch_object_phase_fx_with_view(
                            &fx, bus, true, fx_player, self.services.world_services.shroud(), view,
                        );
                        bus.complete_battle_bus_landing(frame, &mut crate::game_logic::ObjectAudio::queue(view.audio));
                    }
                    result
                },
            );
            #[cfg(not(feature = "game_client"))]
            let (landed, empty_kill) = bus.finish_battle_bus_slow_death_with_fx(
                frame,
                *passenger_count,
                &mut |_name, _object, _at_object| {},
                &mut crate::game_logic::ObjectAudio::queue(&mut self.queued_audio_events),
            );
            if landed {
                self.set_owned_passenger_held(*bus_id, true, presentation_effects);
            } else if empty_kill {
                empty_kills.push((*bus_id, *birth));
            }
        }

        for (bus_id, birth) in empty_kills {
            if !self.spawn_identity_matches(bus_id, birth, epoch) {
                continue;
            }
            self.logistics.transports.battle_bus.record_empty_hulk_destruction();
            if let Some(bus) = self.objects.get_mut(&bus_id) {
                if let Some(body) = bus.condition.damage.battle_bus_body.as_mut() {
                    body.mark_real_death();
                }
            }
            self.apply_owned_kill_with_effects(
                bus_id,
                DamageType::Penalty,
                crate::game_logic::host_usa_pilot::HostDeathType::Extra4,
                presentation_effects,
            )?;
        }
        Ok(())
    }

    /// C++ `Thing::isSignificantlyAboveTerrain`: height-above-terrain, not world Y.
    /// Host Y is up; sample terrain (XZ ground) and fall back to the object's ground cache.
    fn vehicle_is_significantly_above_terrain(&self, vehicle: &crate::game_logic::Object) -> bool {
        let pos = vehicle.get_position();
        let terrain_y = self.terrain_height_at(pos).unwrap_or(vehicle.motion.surface.ground_height);
        vehicle.height_treats_as_airborne(pos.y - terrain_y)
    }

    #[cfg(test)]
    /// Source HijackerUpdate, driven by this exact receiving world.
    pub fn tick_hijacker_updates(&mut self) {
        self.tick_hijacker_updates_with_effects(&mut Default::default())
            .expect("receiving HijackerUpdate failed");
    }
    pub(crate) fn tick_hijacker_updates_with_effects(
        &mut self,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        let riders: Vec<_> = self
            .objects
            .registered()
            .filter(|(_, rider)| rider.abilities.interactions.hijacker.update_active)
            .map(|(id, rider)| {
                (
                    *id,
                    std::sync::Arc::downgrade(&rider.display.visual_draw_identity_token),
                )
            })
            .collect();
        for (rider_id, rider_birth) in riders {
            let same_rider = |object: &Object| {
                rider_birth.ptr_eq(&std::sync::Arc::downgrade(
                    &object.display.visual_draw_identity_token,
                ))
            };
            let Some(rider) = self
                .objects
                .get(&rider_id)
                .filter(|object| same_rider(object))
            else {
                continue;
            };
            if !rider.abilities.interactions.hijacker.in_vehicle {
                if let Some(hijacker) = self
                    .objects
                    .get_mut(&rider_id)
                    .and_then(|rider| rider.abilities.interactions.hijacker.present_mut())
                {
                    hijacker.clear_airborne_when_idle();
                }
                continue;
            }
            let vehicle_id = rider.abilities.interactions.hijacker.vehicle_id;
            // C++ deliberately tests target existence, not effectively-dead.
            // Keep following a retained wreck until the registry removes it.
            let vehicle = vehicle_id.and_then(|id| self.objects.get(&id));
            let Some(vehicle) = vehicle else {
                let eject_pos = rider
                    .abilities.interactions.hijacker
                    .eject_pos
                    .map(glam::Vec3::from_array)
                    .unwrap_or(rider.get_position());
                let was_airborne = rider.abilities.interactions.hijacker.was_airborne;
                let has_ai = rider.has_ai_update_interface();
                {
                    let Some(rider) = self.objects.get_mut(&rider_id) else {
                        continue;
                    };
                    self.partition_manager.attach_receiving_object(rider);
                    let pos = rider.get_position();
                    let footprint = super::super::collide_dispatch::host_object_footprint(rider);
                    self.partition_manager
                        .register_object_geometry(rider_id.0, pos.x, pos.z, footprint);
                    rider.set_drawable_hidden(false);
                    rider.set_status_no_collisions(false);
                    rider.set_status_masked(false);
                    rider.set_status_unselectable(false);
                }
                // No position restore exists in the original eject branch.
                if has_ai {
                    self.enter_base_ai_idle_owned(rider_id, effects)?;
                }
                if !self
                    .objects
                    .get(&rider_id)
                    .is_some_and(|rider| same_rider(rider))
                {
                    continue;
                }
                if was_airborne {
                    self.put_hijacker_in_airborne_parachute_with_effects(
                        rider_id, eject_pos, effects,
                    )?;
                }
                if let Some(rider) = self
                    .objects
                    .get_mut(&rider_id)
                    .filter(|rider| same_rider(rider))
                {
                    // Source module completion follows the optional containment.
                    rider.abilities.interactions.hijacker.clear_on_eject();
                }
                continue;
            };
            let vehicle_id = vehicle_id.expect("existing target has ID");
            let vehicle_birth = std::sync::Arc::downgrade(&vehicle.display.visual_draw_identity_token);
            let position = vehicle.get_position();
            if !self.set_owned_object_position_with_effects(rider_id, position, self.timing.frame, effects)
            {
                continue;
            }
            // Position callback has completed. The source rereads these facts
            // from its original receiving target, not a pre-callback snapshot.
            let same_vehicle = |object: &Object| {
                vehicle_birth.ptr_eq(&std::sync::Arc::downgrade(
                    &object.display.visual_draw_identity_token,
                ))
            };
            let Some(vehicle) = self
                .objects
                .get(&vehicle_id)
                .filter(|vehicle| same_vehicle(vehicle))
            else {
                continue;
            };
            let airborne = self.vehicle_is_significantly_above_terrain(vehicle);
            let eject_pos = vehicle.get_position();
            let vehicle_level = vehicle.veterancy.experience.level;
            let Some(rider) = self
                .objects
                .get_mut(&rider_id)
                .filter(|rider| same_rider(rider))
            else {
                continue;
            };
            rider.abilities.interactions.hijacker.record_vehicle_pose(airborne, eject_pos.to_array());
            let highest = if hijacker_veterancy_rank(vehicle_level)
                > hijacker_veterancy_rank(rider.veterancy.experience.level)
            {
                vehicle_level
            } else {
                rider.veterancy.experience.level
            };
            // Original jacker setter precedes target setter, both with feedback.
            self.set_exact_veterancy_level_with_upgrade_callback(rider_id, highest, effects)?;
            if self
                .objects
                .get(&vehicle_id)
                .is_some_and(|vehicle| same_vehicle(vehicle))
            {
                self.set_exact_veterancy_level_with_upgrade_callback(vehicle_id, highest, effects)?;
            }
        }
        Ok(())
    }
}

fn hijacker_veterancy_rank(level: crate::game_logic::VeterancyLevel) -> u8 {
    use crate::game_logic::VeterancyLevel;
    match level {
        VeterancyLevel::Rookie => 0,
        VeterancyLevel::Veteran => 1,
        VeterancyLevel::Elite => 2,
        VeterancyLevel::Heroic => 3,
    }
}
