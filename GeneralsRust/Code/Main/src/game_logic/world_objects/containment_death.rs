//! Installed containment death callbacks; CPP OpenContain833 and derived overrides.
use super::super::*;

/// C++ `OpenContain::getDamagePercentageToUnits` — INI `DamagePercentToUnits`
/// via `parsePercentToReal` (`100%` → `1.0`). Live `building_data` is never
/// populated, so resolve authored retail percents by container kind.
fn damage_percent_to_units_from_ini(obj: &Object) -> f32 {
    if let Some(percent) = obj.thing().template.transport.contain_module.damage_percent_to_units {
        return percent;
    }
    let authored = obj
        .work.building_data
        .as_ref()
        .map(|bd| bd.damage_percent_to_units)
        .unwrap_or(0.0);
    if authored > 0.0 {
        return authored;
    }
    if obj.is_humvee_style_container() {
        return crate::game_logic::host_humvee::HUMVEE_DAMAGE_PERCENT_TO_UNITS / 100.0;
    }
    if obj.is_battle_bus_style_container() {
        return crate::game_logic::host_battle_bus::BATTLE_BUS_DAMAGE_PERCENT_TO_UNITS / 100.0;
    }
    if obj.is_combat_chinook_style_container() {
        return crate::game_logic::host_combat_chinook::COMBAT_CHINOOK_DAMAGE_PERCENT_TO_UNITS
            / 100.0;
    }
    if obj.is_technical_style_container() {
        return crate::game_logic::host_technical::TECHNICAL_DAMAGE_PERCENT_TO_UNITS / 100.0;
    }
    if obj.is_troop_crawler_style_container() {
        return crate::game_logic::host_troop_crawler::TROOP_CRAWLER_DAMAGE_PERCENT_TO_UNITS
            / 100.0;
    }
    if obj.is_listening_outpost_style_container() {
        return crate::game_logic::host_listening_outpost::LISTENING_OUTPOST_DAMAGE_PERCENT_TO_UNITS
            / 100.0;
    }
    if obj.is_overlord_style_container() || obj.transit.passengers.is_helix_transport {
        return crate::game_logic::host_overlord_addons::OVERLORD_CONTAIN_DAMAGE_PERCENT_TO_UNITS;
    }
    if obj.plays(crate::game_logic::Role::Ambulance) {
        return crate::game_logic::host_heal::AMBULANCE_TRANSPORT_DAMAGE_PERCENT_TO_UNITS;
    }
    if obj.identity.template_name.to_ascii_lowercase().contains("firebase") {
        // Retail AmericaFireBase DamagePercentToUnits 100% (parsePercentToReal).
        return 1.0;
    }
    // C++ OpenContainModuleData default DamagePercentToUnits.
    0.0
}

/// C++ TransportContain (and subclasses) override `killRidersWhoAreNotFreeToExit`.
/// OpenContain / Garrison / Tunnel / Cave do not.
fn transport_contain_kills_unfree_riders(obj: &Object) -> bool {
    use crate::game_logic::ContainModuleKind;
    matches!(
        obj.thing().template.transport.contain_module.kind,
        ContainModuleKind::Transport
            | ContainModuleKind::RailedTransport
            | ContainModuleKind::RiderChange
            | ContainModuleKind::InternetHack
    ) || obj.is_overlord_style_container()
        || obj.transit.passengers.is_helix_transport
        || obj.transit.passengers.is_battle_bus_transport
        || obj.transit.passengers.is_technical_transport
        || obj.transit.passengers.is_humvee_transport
        || obj.transit.passengers.is_troop_crawler_transport
        || obj.transit.passengers.is_combat_chinook_transport
        || obj.transit.passengers.is_listening_outpost_transport
}

/// C++ `Pathfinder::validMovementTerrain` at the hull (AIPathfind.cpp:4763-4783).
fn valid_rider_movement_terrain(
    grid: &crate::game_logic::PathfindingGrid,
    surfaces: u32,
    world_pos: glam::Vec3,
) -> bool {
    use crate::game_logic::locomotor_bootstrap::valid_locomotor_surfaces_for_cell_type;
    use generals_sim::pathfinding::PathfindCellType;
    let cell = grid.world_to_grid(world_pos);
    if !grid.is_valid_pos(cell) {
        return false;
    }
    let ty = grid.cell_type(cell);
    if matches!(
        ty,
        PathfindCellType::Obstacle | PathfindCellType::Impassable
    ) {
        return true;
    }
    (surfaces & valid_locomotor_surfaces_for_cell_type(ty)) != 0
}

/// C++ `TransportContain::isSpecificRiderFreeToExit` (TransportContain.cpp:536-567).
pub(in crate::game_logic) fn is_specific_rider_free_to_exit(
    container: &Object,
    rider: &Object,
    grid: &crate::game_logic::PathfindingGrid,
) -> bool {
    if let Some(ai) = container.aircraft.chinook_ai.as_ref() {
        let can_rappel =
            generals_sim::chinook::ChinookAi::passenger_kind_can_rappel(
                rider.is_kind_of(KindOf::Infantry),
            );
        if ai.ai_free_to_exit(can_rappel)
            != generals_sim::chinook::ChinookFreeToExit::FreeToExit
        {
            return false;
        }
    }
    let airborne = container.is_kind_of(KindOf::Aircraft)
        || container.status.airborne_target
        || (container.motion.locomotor.locomotor_surfaces & crate::game_logic::object::LOCO_SURFACE_AIR) != 0;
    if airborne {
        return true;
    }
    if !rider.has_ai_update_interface() || rider.motion.locomotor.cur_locomotor_name.is_none() {
        return false;
    }
    let surfaces = if rider.motion.locomotor.locomotor_surfaces != 0 {
        rider.motion.locomotor.locomotor_surfaces
    } else {
        Object::default_locomotor_surfaces_for_template(&rider.thing().template)
    };
    if surfaces == 0 {
        return false;
    }
    valid_rider_movement_terrain(grid, surfaces, container.get_position())
}

impl GameLogic {
    /// Whoever lives through it stands beside the ruin afterwards, not in it.
    pub(in crate::game_logic) fn complete_installed_containment_death_with_effects(
        &mut self,
        id: ObjectId,
        killer: Option<Team>,
        input: Option<crate::game_logic::object::OnDieInput>,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        let inside = if self.rules.motion_rules.enhanced() {
            self.objects.get(&id).filter(|o| o.is_kind_of(crate::game_logic::KindOf::Structure))
                .map(|o| (crate::game_logic::survivors::Walls::of(o), o.contained_unit_ids().to_vec()))
        } else { None };
        self.finish_installed_containment_death_with_effects(id, killer, input, presentation_effects)?;
        if let Some((walls, men)) = inside { self.step_clear(&walls, &men, presentation_effects); }
        Ok(())
    }

    fn finish_installed_containment_death_with_effects(
        &mut self,
        id: ObjectId,
        killer: Option<Team>,
        input: Option<crate::game_logic::object::OnDieInput>,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        let Some(container) = self.objects.get(&id) else {
            return Ok(());
        };
        if container.thing().template.transport.contain_module.kind == ContainModuleKind::Parachute {
            self.parachute_on_die_owned(id, input, presentation_effects)?;
            return self.complete_open_contain_death_with_effects(id, killer, presentation_effects);
        }
        let applicable = container
            .thing()
            .template
            .transport.contain_module
            .death_rules
            .as_ref()
            .is_none_or(|rules| {
                rules.allows(
                    container.status.death_type,
                    container.veterancy.experience.level,
                    container.object_status_mask_for_queries(),
                )
            });
        if container.is_tunnel_network_style_container() {
            if !applicable {
                return Ok(());
            }
            self.unregister_tunnel_containment_with_effects(id, presentation_effects)?;
            return Ok(());
        }
        if container.is_cave_style_container() {
            if !applicable {
                return Ok(());
            }
            if container.status.under_construction {
                return Ok(());
            }
            let index = container.transit.passengers.cave_index;
            if self.economy.infrastructure.cave_system.index_of(id).is_none() {
                return Ok(());
            }
            let outcome = self.economy.infrastructure.cave_system.on_cave_destroyed(id);
            if outcome.cave_in {
                let riders: Vec<_> = outcome.cave_in_units.into_iter().filter_map(|id| {
                    self.objects.get(&id).map(|object| {
                        (id, std::sync::Arc::downgrade(&object.display.visual_draw_identity_token))
                    })
                }).collect();
                for (child, birth) in riders {
                    if !self.objects.get(&child).is_some_and(|object| {
                        birth.ptr_eq(&std::sync::Arc::downgrade(&object.display.visual_draw_identity_token))
                    }) {
                        continue;
                    }
                    self.objects.get_mut(&child).expect("cave-in rider remains installed")
                        .finish_containment_reference_with_partition_owner(
                            None, false, &mut self.partition_manager,
                        );
                    // TunnelTracker cave-in is direct destruction, not body death.
                    self.destroy_object_with_effects(child, presentation_effects)?;
                }
                self.economy.infrastructure.cave_system.finish_cave_in(index);
            } else if let Some(entrance) = outcome.remapped_to {
                for child in self.economy.infrastructure.cave_system.contained_for_index(index) {
                    if let Some(child) = self.objects.get_mut(&child) {
                        if child.transit.contained_by == Some(id) {
                            child.finish_containment_reference_with_partition_owner(
                                Some(entrance), true, &mut self.partition_manager,
                            );
                        }
                    }
                }
            }
            return Ok(());
        }
        let parachute_airborne = container.effects.payload.paradrop_parachute
            || container
                .identity.template_name
                .eq_ignore_ascii_case(crate::game_logic::host_car_bomb::HIJACKER_PARACHUTE_NAME);
        let position = container.get_position();
        let airborne = parachute_airborne
            && crate::game_logic::host_usa_pilot::should_apply_parachute_free_fall_damage(
                true, position.y,
            );
        if airborne {
            let riders = container.contained_units();
            // ParachuteContain618 removes the literal roster before damaging
            // its first rider; the subsequent OpenContain sees an empty list.
            for &rider in &riders {
                self.remove_direct_contained_child_with_effects(id, rider, presentation_effects)?;
            }
            if let Some(rider) = riders.first() {
                self.apply_rider_free_fall_damage_with_effects(
                    *rider,
                    position,
                    presentation_effects,
                )?;
            }
            self.weapons.bombs.car_bomb.record_airborne_parachute_free_fall();
        }
        if applicable {
            let portable = self.objects.get(&id)
                .filter(|container| container.transit.passengers.is_helix_transport)
                .and_then(|container| container.transit.passengers.overlord_portable_occupant);
            if let Some(portable) = portable {
                let _ = self.apply_owned_kill_with_effects(
                    portable,
                    crate::game_logic::combat::DamageType::Unresistable,
                    crate::game_logic::host_usa_pilot::HostDeathType::Normal,
                    presentation_effects,
                );
            }
        }
        self.complete_open_contain_death_with_effects(id, killer, presentation_effects)
    }

    pub(in crate::game_logic) fn scatter_dying_transport_rider_with_effects(
        &mut self,
        container_id: ObjectId,
        rider_id: ObjectId,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) {
        let Some(container_id_birth) = self
            .objects
            .get(&container_id)
            .map(|object| std::sync::Arc::downgrade(&object.display.visual_draw_identity_token))
        else {
            return;
        };

        let Some(container) = self.objects.get(&container_id) else {
            return;
        };
        if (container.is_alive() && !container.status.on_die_started)
            || !self
                .objects
                .get(&rider_id)
                .is_some_and(|rider| rider.is_alive() && rider.has_ai_update_interface())
        {
            return;
        }
        let position = container.get_position();
        let geometry = &(*container.geometry_info());
        let radius = if geometry.authored {
            geometry.bounding_circle_radius()
        } else {
            container
                .display.selection_radius
                .max(container.thing().geometry.radius)
        };
        {
            let rider = self
                .objects
                .get_mut(&rider_id)
                .expect("installed contain rider");
            rider.stop_moving(&mut crate::game_logic::ObjectAudio::queue(
                &mut self.queued_audio_events,
            ));
            rider.targeting.target = None;
        }
        Self::set_owned_containment_in_parts(
            &mut self.objects,
            &mut self.partition_manager,
            &mut self.roster.ai_groups,
            &mut self.pathfinding_system,
            rider_id,
            None,
            true,
        );
        let (destination, orientation) = generals_sim::containment_exit::scatter_from_container(
            position,
            radius,
            |lo, hi| self.timing.logic_random.next_real(lo, hi),
        );
        if let Some(rider) = self.objects.get_mut(&rider_id) {
            // OpenContain.cpp694 sets the scatter facing before setPosition700.
            rider.set_orientation_with_effects(
                orientation,
                &mut effects.reborrow_for_world(&mut self.partition_manager, &self.host_trigger_world, &self.team_factory),
            );
        }
        if !self.set_owned_object_position_with_effects(rider_id, position, self.timing.frame, effects) {
            return;
        }
        if !self.objects.get(&container_id).is_some_and(|object| {
            container_id_birth.ptr_eq(&std::sync::Arc::downgrade(
                &object.display.visual_draw_identity_token,
            ))
        }) {
            return;
        }
        if let Some(rider) = self.objects.get_mut(&rider_id) {
            rider.set_ai_state(
                AIState::Moving,
                self.timing.frame,
                &mut crate::game_logic::ObjectAudio::queue(&mut self.queued_audio_events),
            );
            rider.status.moving = true;
            rider.motion.blocking.ignored_obstacle_id = Some(container_id);
            rider.motion.collision.collision_interaction.ignore_collisions_with = Some(container_id);
            rider.set_status_attacking(false);
        }
        self.path_approach_with_state_ignoring(
            rider_id,
            destination,
            AIState::Moving,
            Some(container_id),
        );
    }

    pub(in crate::game_logic) fn complete_open_contain_death_with_effects(
        &mut self,
        container_id: ObjectId,
        _killer: Option<Team>,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        let Some(container) = self.objects.get(&container_id) else {
            return Ok(());
        };
        if !container
            .thing()
            .template
            .transport.contain_module
            .death_rules
            .as_ref()
            .is_none_or(|rules| {
                rules.allows(
                    container.status.death_type,
                    container.veterancy.experience.level,
                    container.object_status_mask_for_queries(),
                )
            })
        {
            return Ok(());
        }
        let riders = container.contained_units();
        let damage_percentage = damage_percent_to_units_from_ini(container);
        let passenger_death_type = if container
            .thing()
            .template
            .transport.contain_module
            .burned_death_to_units
        {
            crate::game_logic::host_usa_pilot::HostDeathType::Burned
        } else {
            crate::game_logic::host_usa_pilot::HostDeathType::Normal
        };
        let container_team = container.team;
        let kill_unfree = transport_contain_kills_unfree_riders(container);
        let destroy_unfree = container
            .thing()
            .template
            .transport.contain_module
            .destroy_riders_who_are_not_free_to_exit;
        // CPP processDamageToContained completes before the free-to-exit pass.
        for id in &riders {
            let mut died = false;
            if damage_percentage > 0.0 {
                if let Some(rider) = self.objects.get(id) {
                    let damage = rider.active_body_ledger.max_health * damage_percentage;
                    let receiving_damage_id = rider.id;
                    died = self.apply_settled_damage_owned_with_effects(
                        receiving_damage_id,
                        damage,
                        Some(container_id),
                        crate::game_logic::combat::DamageType::Unresistable,
                        passenger_death_type,
                        None,
                        presentation_effects,
                    )?;
                    if !died
                        && damage_percentage == 1.0
                        && self.objects.get(id).is_some_and(Object::is_alive)
                    {
                        died = self
                            .apply_owned_kill_with_effects(
                                *id,
                                crate::game_logic::combat::DamageType::Unresistable,
                                crate::game_logic::host_usa_pilot::HostDeathType::Normal,
                                presentation_effects,
                            )?
                            .is_some_and(|result| result.destroyed());
                    }
                }
            }
            if died {
                self.mark_object_for_destruction_with_effects(
                    *id,
                    Some(container_team),
                    presentation_effects,
                )?;
            }
        }
        for &id in &riders {
            // Resolve after the preceding damage callbacks, as CPP does.
            let free = !kill_unfree
                || self
                    .objects
                    .get(&container_id)
                    .zip(self.objects.get(&id))
                    .is_some_and(|(container, rider)| {
                        is_specific_rider_free_to_exit(
                            container,
                            rider,
                            &self.pathfinding_system.grid,
                        )
                    });
            if !free && self.objects.get(&id).is_some_and(Object::is_alive) {
                if destroy_unfree {
                    self.destroy_object_with_effects(id, presentation_effects)?;
                    continue;
                }
                let _ = self.apply_owned_kill_with_effects(
                    id,
                    crate::game_logic::combat::DamageType::Unresistable,
                    crate::game_logic::host_usa_pilot::HostDeathType::Normal,
                    presentation_effects,
                );
            }
        }
        for id in riders {
            self.remove_direct_contained_child_with_effects(
                container_id,
                id,
                presentation_effects,
            )?;
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "containment_death_owner_tests.rs"]
mod containment_death_owner_tests;
