#[derive(Clone)]
struct RiderChangeEnterPlan {
    rider: crate::game_logic::RiderChangeRiderMetadata,
    /// Resolved before the first eject mutation.  A missing/changed host
    /// locomotor cannot therefore strand both riders after an old rider was
    /// removed from the bike.
    active_locomotor_name: String,
    /// The resolved active set member for the container's current surface
    /// (C++ `chooseGoodLocomotorFromCurrentSet`, AIUpdate.cpp:828-853).  Do
    /// not reduce this to the old three-field `Movement` bridge: C++
    /// chooseLocomotorSet also changes braking, damage movement, surface
    /// capability, and physics options.
    active_locomotor: crate::game_logic::locomotor_bootstrap::LocomotorDefinition,
    previous_riders: Vec<ObjectId>,
    /// C++ `wasSelected` is an in-game/local selection fact.  Keep the
    /// owning local player so the object bit and the player's selection list
    /// move together after a successful board.
    incoming_selection_player: Option<u32>,
    incoming_was_selected: bool,
    incoming_veterancy: VeterancyLevel,
}

/// Clear exactly the RiderChange state currently represented by the active
/// host.  C++ additionally clears `DOOR_1_CLOSING` while removing a rider;
/// keep that flag out of the next rider's model state even if an interrupted
/// generic transport animation left it behind.
fn clear_rider_change_runtime_state(
    container: &mut Object,
    authored_rider: Option<&crate::game_logic::RiderChangeRiderMetadata>,
    frame: u32,
) {
    let authored_model_mask = authored_rider
        .map(|rider| rider.model_condition_mask)
        .unwrap_or(0);
    let authored_status_mask = authored_rider
        .map(|rider| rider.object_status_mask)
        .unwrap_or(0);
    let door_closing_mask =
        crate::game_logic::host_enum_table_residual::model_condition_bit_name_index(
            "DOOR_1_CLOSING",
        )
        .filter(|bit| *bit < 128)
        .map(|bit| 1u128 << bit)
        .unwrap_or(0);

    let model_mask = authored_rider.map_or(container.rider_change.model_condition_mask, |_| authored_model_mask);
    let rider_status_mask = authored_rider.map_or(container.rider_change.object_status_mask, |_| authored_status_mask);
    container.model_condition_bits &= !(model_mask | door_closing_mask);
    container.rider_change.clear_masks(model_mask, rider_status_mask);
    let receiving = container.thing().template.has_receiving_weapon_sets();
    if let Some(rider) = authored_rider {
        container.mutate_rider_weapon_condition_at_frame(&rider.weapon_set, false, frame);
    } else {
        container.set_rider_weapon_condition_at_frame(None, frame);
    }
    container.clear_object_status_mask_bits(rider_status_mask);
    if authored_rider.is_none_or(|rider| container.rider_change.active_slot == Some(rider.slot)) {
        container.rider_change.clear_active_binding();
        container.combat_cycle_rider = 0;
    }
    if !receiving {
        let _ = container.replace_weapon_set_slot(0, None);
        let _ = container.replace_weapon_set_slot(1, None);
    }
}

/// Apply every Locomotor.ini field for which the live host Object has an
/// authoritative representation.  This is deliberately one helper so an
/// atomic RiderChange replacement cannot accidentally update its nominal
/// speed while leaving the old rider's braking, damage, or surface state.
fn apply_rider_change_locomotor_binding(
    container: &mut Object,
    binding: &crate::game_logic::locomotor_bootstrap::LocomotorDefinition,
) {
    crate::game_logic::locomotor_bootstrap::apply_host_locomotor_binding(container, binding);
}

impl GameLogic {
    /// Validate every mutable participant in the RiderChange replacement
    /// before taking the first item out of the old containment list.  The
    /// simulation is single-threaded, so once this returns `Some` the
    /// following transaction has no fallible lookup or capacity operation.
    fn rider_change_enter_plan(
        &self,
        rider_id: ObjectId,
        container_id: ObjectId,
        initial_payload: bool,
    ) -> Option<RiderChangeEnterPlan> {
        if !initial_payload && !self.can_unit_enter_normal_target(rider_id, container_id) {
            return None;
        }
        let rider = self.objects.get(&rider_id)?;
        let container = self.objects.get(&container_id)?;
        if initial_payload
            && (!container.thing().template.contain_module
                    .leftover_kind_masks_admit(rider.kind_of_cpp_mask())
                || !container.allows_normal_enter_for_relationship(
                    self.normal_enter_relationship(rider, container),
                ))
        {
            return None;
        }
        if !container.supports_authored_rider_change_normal_enter() {
            // A parsed roster is the sole admission/effect capability.  Do
            // not use a Combat Bike basename or legacy transport flag here:
            // those are old bootstrap state, not RiderChange authority.
            return None;
        }
        // RiderChangeContain is a one-rider mobile module.  The transaction
        // below writes the mobile occupant list directly after preflight; a
        // malformed structure carrying the same Behavior would otherwise
        // have a different authoritative list (`BuildingData`) and could
        // lose the rider.  Reject it before the first mutation.
        if container.building_data.is_some() {
            return None;
        }
        let rider_metadata = self.equivalent_rider_change_row(container, rider)?.clone();
        // Parse-time metadata can outlive a LocomotorStore reload or an old
        // snapshot.  Re-resolve the complete exact authored SET_NORMAL /
        // SET_SLUGGISH row before any eject mutation; no generic
        // template/default locomotor (nor a single arbitrarily chosen
        // surface member) is a valid substitute for this RiderN set.
        let active_locomotor_name = rider_metadata.active_locomotor_name.clone()?;
        let set_ok = rider_metadata
            .locomotor_set
            .eq_ignore_ascii_case("SET_NORMAL")
            || rider_metadata
                .locomotor_set
                .eq_ignore_ascii_case("SET_SLUGGISH");
        if !set_ok
            || rider_metadata.active_locomotor_names.is_empty()
            || rider_metadata.active_locomotor_surfaces == 0
        {
            return None;
        }

        let complete = crate::game_logic::locomotor_bootstrap::resolve_complete_host_locomotor_set(
            &rider_metadata.active_locomotor_names,
            self.locomotor_definitions.receiving(),
        )?;
        let names_match_metadata = complete.locomotor_names.len()
            == rider_metadata.active_locomotor_names.len()
            && complete
                .locomotor_names
                .iter()
                .zip(rider_metadata.active_locomotor_names.iter())
                .all(|(resolved, parsed)| resolved.eq_ignore_ascii_case(parsed));
        if !names_match_metadata
            || !complete
                .representative_name
                .eq_ignore_ascii_case(&active_locomotor_name)
            || complete.locomotor_surfaces != rider_metadata.active_locomotor_surfaces
        {
            // Do not let stale parsed metadata turn a changed/ambiguous
            // Locomotor store into a partial replacement transaction.
            return None;
        }
        // C++ `RiderChangeContain::onContaining` calls
        // ai->chooseLocomotorSet(SET_*) (RiderChangeContain.cpp:215) and the
        // AI then binds the member for the current position surface
        // (`chooseGoodLocomotorFromCurrentSet`, AIUpdate.cpp:828-853).
        let container_cell = self
            .pathfinding_system
            .grid
            .world_to_grid(container.get_position());
        let acceptable =
            crate::game_logic::locomotor_bootstrap::valid_locomotor_surfaces_for_cell_type(
                self.pathfinding_system.grid.cell_type(container_cell),
            );
        let (active_locomotor_name, active_locomotor) =
            crate::game_logic::locomotor_bootstrap::choose_host_locomotor_set_member_for_surfaces(
                &complete.locomotor_names,
                acceptable,
                self.locomotor_definitions.receiving(),
            )?;
        let occupants = container.contained_units();
        let incoming_selection_player = rider
            .owner_player_id
            .filter(|player_id| rider.status.selected && self.is_local_player(*player_id));
        if !initial_payload && occupants.contains(&rider_id) {
            // A stale duplicate Enter is harmless only when the relationship
            // is already internally consistent; the caller repairs the rider
            // state below without adding it a second time.
            return (rider.contained_by == Some(container_id)).then_some(RiderChangeEnterPlan {
                rider: rider_metadata,
                active_locomotor_name,
                active_locomotor,
                previous_riders: vec![rider_id],
                incoming_selection_player,
                incoming_was_selected: incoming_selection_player.is_some(),
                incoming_veterancy: rider.experience.level,
            });
        }
        if rider.contained_by.is_some() {
            // `execute_enter` removes an old container before pathing.  If a
            // stale link survives that stage, do not let this transaction make
            // a unit belong to two containers.
            return None;
        }
        let previous_riders = if initial_payload || !container.initial_transport_payload_created {
            Vec::new()
        } else {
            occupants
        };
        for &previous_rider_id in &previous_riders {
            let previous = self.objects.get(&previous_rider_id)?;
            if previous_rider_id == rider_id
                || !previous.is_alive()
                || previous.contained_by != Some(container_id)
                || self.equivalent_rider_change_row(container, previous).is_none()
            {
                return None;
            }
        }
        if incoming_selection_player.is_some() && !container.status.selected && !container.is_selectable()
        {
            // Selection transfer is a modeled C++ side effect.  Do not drop a
            // selected rider into an unselectable custom container and pretend
            // the transfer succeeded.
            return None;
        }
        Some(RiderChangeEnterPlan {
            rider: rider_metadata,
            active_locomotor_name,
            active_locomotor,
            previous_riders,
            incoming_selection_player,
            incoming_was_selected: incoming_selection_player.is_some(),
            incoming_veterancy: rider.experience.level,
        })
    }

    /// Complete the C++ `RiderChangeContain::onContaining` replacement at the
    /// arrival boundary.  This intentionally bypasses generic
    /// `Object::add_occupant`: C++ ignores capacity, ejects the prior rider,
    /// and boards the new rider as one ordered transaction.
    pub(in super::super::super) fn rider_change_enter_at_arrival(
        &mut self,
        rider_id: ObjectId,
        container_id: ObjectId,
    ) -> generals_sim::GameLogicResult<bool> {
        self.rider_change_enter_at_arrival_with_effects(
            rider_id,
            container_id,
            &mut Default::default(),
        )
    }

    pub(in crate::game_logic) fn rider_change_enter_at_arrival_with_effects(
        &mut self,
        rider_id: ObjectId,
        container_id: ObjectId,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<bool> {
        self.rider_change_enter_with_effects(rider_id, container_id, false, effects)
    }

    pub(in crate::game_logic) fn rider_change_initial_payload_with_effects(
        &mut self,
        rider_id: ObjectId,
        container_id: ObjectId,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<bool> {
        self.rider_change_enter_with_effects(rider_id, container_id, true, effects)
    }

    fn rider_change_enter_with_effects(
        &mut self,
        rider_id: ObjectId,
        container_id: ObjectId,
        initial_payload: bool,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<bool> {
        let tree_move_frame = self.frame;
        let veterancy_health_bonus = self.veterancy_health_bonus;
        let Some(plan) = self.rider_change_enter_plan(rider_id, container_id, initial_payload) else {
            return Ok(false);
        };

        let rider_birth = std::sync::Arc::downgrade(
            &self
                .objects
                .get(&rider_id)
                .expect("preflight rider")
                .visual_draw_identity_token,
        );
        let container_birth = std::sync::Arc::downgrade(
            &self
                .objects
                .get(&container_id)
                .expect("preflight container")
                .visual_draw_identity_token,
        );
        let previous_births: Vec<_> = plan.previous_riders.iter().filter_map(|id| {
            self.objects.get(id).map(|object| (*id,
                std::sync::Arc::downgrade(&object.visual_draw_identity_token)))
        }).collect();
        let same_rider = |world: &Self| {
            world.objects.get(&rider_id).is_some_and(|object| {
                rider_birth.ptr_eq(&std::sync::Arc::downgrade(
                    &object.visual_draw_identity_token,
                ))
            })
        };
        let same_container = |world: &Self| {
            world.objects.get(&container_id).is_some_and(|object| {
                container_birth.ptr_eq(&std::sync::Arc::downgrade(
                    &object.visual_draw_identity_token,
                ))
            })
        };
        let same_previous = |world: &Self, id| {
            previous_births.iter().find(|(previous_id, _)| *previous_id == id).is_some_and(|(_, birth)| {
                world.objects.get(&id).is_some_and(|object| {
                    birth.ptr_eq(&std::sync::Arc::downgrade(
                        &object.visual_draw_identity_token,
                    ))
                })
            })
        };

        // Idempotent duplicate: retain the valid existing relation but repair
        // the arrival state without disturbing veterancy or rider effects.
        if plan.previous_riders.as_slice() == [rider_id] {
            if let Some(rider) = self.objects.get_mut(&rider_id) {
                rider.stop_moving(&mut crate::game_logic::ObjectAudio::queue(
                    &mut self.queued_audio_events,
                ));
                rider.target = Some(container_id);
                let containment_actor_id = rider.id;
                Self::set_owned_containment_in_parts(
                    &mut self.objects,
                    &mut self.partition_manager,
                    &mut self.ai_groups,
                    &mut self.pathfinding_system,
                    containment_actor_id,
                    Some(container_id),
                    true,
                );
                // C++ redeploy observes this receiving container at the call.
                let position = self
                    .objects
                    .get(&container_id)
                    .expect("same container")
                    .get_position();
                if !self.set_owned_object_position_with_effects(
                    rider_id,
                    position,
                    tree_move_frame,
                    effects,
                ) || !same_rider(self)
                    || !same_container(self)
                {
                    return Ok(false);
                }
                let rider = self
                    .objects
                    .get_mut(&rider_id)
                    .expect("validated original rider");
                rider.set_ai_state(
                    AIState::Docked,
                    self.frame,
                    &mut crate::game_logic::ObjectAudio::queue(&mut self.queued_audio_events),
                );
                rider.set_status_moving(false);
                rider.set_status_attacking(false);
            }
            self.admit_object_drawable_deselection(rider_id);
            return Ok(true);
        }

        // C++ OpenContain::addToContain checkAndDetonateBoobyTrap(rider).
        if self.should_cancel_containment_after_booby_trap_with_effects(
            container_id,
            rider_id,
            effects,
        )? {
            return Ok(false);
        }

        if !same_rider(self)
            || !same_container(self)
            || plan.previous_riders.iter().any(|id| !same_previous(self, *id))
        {
            return Ok(false);
        }

        // Phase 1: eject the old rider.  All IDs/list membership were checked
        // above, so the remove cannot fail after any state has changed.
        for &previous_rider_id in &plan.previous_riders {
            let (previous_metadata, bike_veterancy, previous_has_controller) = {
                let container = self
                    .objects
                    .get(&container_id)
                    .expect("RiderChange preflight container disappeared");
                let previous = self
                    .objects
                    .get(&previous_rider_id)
                    .expect("RiderChange preflight rider disappeared");
                (
                    self.equivalent_rider_change_row(container, previous)
                        .expect("RiderChange preflight roster disappeared")
                        .clone(),
                    container.experience.level,
                    previous.owner_player_id.is_some(),
                )
            };
            let removed = self
                .objects
                .get_mut(&container_id)
                .expect("RiderChange preflight container disappeared")
                .remove_occupant_with_partition_owner(
                    previous_rider_id,
                    &mut self.ownership_events,
                    &mut self.partition_manager,
                );
            debug_assert!(removed, "RiderChange preflight must make eject infallible");
            if !removed {
                return Ok(false);
            }
            if let Some(previous) = self.objects.get_mut(&previous_rider_id) {
                previous.stop_moving(&mut crate::game_logic::ObjectAudio::queue(
                    &mut self.queued_audio_events,
                ));
                // C++ delegates the exact exit-door/path placement to
                // TransportContain::aiEvacuateInstantly.  That authored
                // exit-path matrix is not represented by this bounded host;
                // keep the ejected rider at the container origin instead of
                // fabricating a pseudo-random offset.
                let containment_actor_id = previous.id;
                let position = self
                    .objects
                    .get(&container_id)
                    .expect("same container")
                    .get_position();
                self.change_owned_containment_world_membership(containment_actor_id, true);
                if !self.set_owned_object_position_with_effects(
                    previous_rider_id,
                    position,
                    tree_move_frame,
                    effects,
                ) || !same_previous(self, previous_rider_id)
                    || !same_container(self)
                    || !same_rider(self)
                {
                    return Ok(false);
                }
                // TransportContain::onRemoving runs while onRemovedFrom has
                // yet to clear the original bike reference.
                self.set_owned_passenger_held(previous_rider_id, false, effects);
                if !same_previous(self, previous_rider_id) || !same_container(self) || !same_rider(self) {
                    return Ok(false);
                }
                Self::set_owned_containment_in_parts(
                    &mut self.objects,
                    &mut self.partition_manager,
                    &mut self.ai_groups,
                    &mut self.pathfinding_system,
                    containment_actor_id,
                    None,
                    true,
                );
                let previous = self
                    .objects
                    .get_mut(&containment_actor_id)
                    .expect("containment operation preserves this birth");
                previous.clear_target(&mut crate::game_logic::ObjectAudio::queue(
                    &mut self.queued_audio_events,
                ));
                let previous_id = previous.id;
                let _ = previous;
                self.set_ai_state_decision_aware_with_effects(previous_id, AIState::Idle, effects)?;
                if !same_previous(self, previous_id) || !same_container(self) || !same_rider(self) {
                    return Ok(false);
                }
                let previous = self
                    .objects
                    .get_mut(&previous_id)
                    .expect("validated original rider");
                previous.set_status_moving(false);
                previous.set_status_attacking(false);
                previous.deselect();
                if previous_has_controller {
                    previous.set_rider_change_veterancy_level_with_health_bonus_table(
                        bike_veterancy,
                        &veterancy_health_bonus,
                        self.locomotor_definitions.receiving(),
                        self.frame,
                    );
                }
            }
            self.admit_object_drawable_deselection(previous_rider_id);
            if let Some(container) = self.objects.get_mut(&container_id) {
                clear_rider_change_runtime_state(container, Some(&previous_metadata), self.frame);
                if previous_has_controller {
                    container.set_rider_change_veterancy_level_with_health_bonus_table(
                        VeterancyLevel::Rookie,
                        &veterancy_health_bonus,
                        self.locomotor_definitions.receiving(),
                        self.frame,
                    );
                }
            }
        }

        // OpenContain adds the rider to its list before redeployment and
        // RiderChangeContain::onContaining applies the RiderN state.
        {
            let container = self
                .objects
                .get_mut(&container_id)
                .expect("RiderChange preflight container disappeared");
            container.occupants.push(rider_id);
        }
        {
            let rider = self
                .objects
                .get_mut(&rider_id)
                .expect("RiderChange preflight incoming rider disappeared");
            rider.stop_moving(&mut crate::game_logic::ObjectAudio::queue(
                &mut self.queued_audio_events,
            ));
            rider.set_status_attacking(false);
            rider.target_location = None;
            rider.set_status_force_attack(false);
            rider.target = Some(container_id);
            let containment_actor_id = rider.id;
            self.change_owned_containment_world_membership_with_track_effects(
                containment_actor_id,
                false,
                effects,
            );
            let position = self
                .objects
                .get(&container_id)
                .expect("same container")
                .get_position();
            if !self.set_owned_object_position_with_effects(
                rider_id,
                position,
                tree_move_frame,
                effects,
            ) || !same_rider(self)
                || !same_container(self)
            {
                return Ok(false);
            }
            let container = self
                .objects
                .get_mut(&container_id)
                .expect("validated original container");
            container.model_condition_bits |= plan.rider.model_condition_mask;
            container.mutate_rider_weapon_condition_at_frame(&plan.rider.weapon_set, true, self.frame);
            container.apply_object_status_mask_bits(plan.rider.object_status_mask);
            container.rider_change.install_rider(
                plan.rider.slot,
                plan.rider.model_condition_mask,
                plan.rider.object_status_mask,
                plan.rider.locomotor_set.clone(),
                plan.active_locomotor_name.clone(),
            );
            container.set_command_set_override(Some(plan.rider.command_set.clone()));
            if container.status.stealthed {
                container.set_status_detected(true);
            }
            apply_rider_change_locomotor_binding(container, &plan.active_locomotor);
            let rider = self
                .objects
                .get_mut(&rider_id)
                .expect("validated original rider");
            rider.set_ai_state(
                AIState::Docked,
                self.frame,
                &mut crate::game_logic::ObjectAudio::queue(&mut self.queued_audio_events),
            );
            rider.set_status_moving(false);
            rider.set_rider_change_veterancy_level_with_health_bonus_table(
                VeterancyLevel::Rookie,
                &veterancy_health_bonus,
                self.locomotor_definitions.receiving(),
                self.frame,
            );
            rider.deselect();
        }

        // The authored weapon-set condition was applied above.  The slot
        // ordinal is only a presentation mirror, never a synthetic weapon.
        self.objects.get_mut(&container_id).unwrap().combat_cycle_rider = plan.rider.slot;
        if let Some(container) = self.objects.get_mut(&container_id) {
            container.set_rider_change_veterancy_level_with_health_bonus_table(
                plan.incoming_veterancy,
                &veterancy_health_bonus,
                self.locomotor_definitions.receiving(),
                self.frame,
            );
            if plan.incoming_was_selected && !container.status.selected {
                container.select();
            }
        }
        // RiderChange applies its roster, locomotor, and experience before
        // the TransportContain callback. OpenContain installs the link after.
        self.set_owned_passenger_held(rider_id, true, effects);
        if !same_rider(self) || !same_container(self) {
            return Ok(false);
        }
        self.objects.get_mut(&rider_id).unwrap().finish_containment_reference_with_partition_owner(
            Some(container_id), true, &mut self.partition_manager,
        );
        self.admit_object_drawable_deselection(rider_id);
        if let Some(player_id) = plan.incoming_selection_player {
            if self.is_local_selection_player(player_id) {
                self.admit_local_drawable_selected(container_id);
            }
            // C++ sends MSG_CREATE_SELECTED_GROUP(false, bike) before
            // TransportContain automatically deselects the rider.  Mirror
            // both the per-object bits above and the authoritative local
            // selection roster, preserving every unrelated selected unit.
            if let Some(player) = self.players.get_mut(&player_id) {
                player.selected_objects.retain(|id| *id != rider_id);
                if !player.selected_objects.contains(&container_id) {
                    player.selected_objects.push(container_id);
                }
            }
        }
        self.record_combat_cycle_residual_load();
        Ok(true)
    }

    /// C++ `RiderChangeContain::onRemoving` outside of rider replacement.
    /// Explicit exit and teardown of an installed rider share this callback.
    pub(in super::super::super) fn rider_change_remove_occupant(
        &mut self,
        container_id: ObjectId,
        rider_id: ObjectId,
    ) -> bool {
        self.rider_change_remove_occupant_with_effects(
            container_id,
            rider_id,
            &mut Default::default(),
        )
    }
    pub(in super::super::super) fn rider_change_remove_occupant_with_effects(
        &mut self,
        container_id: ObjectId,
        rider_id: ObjectId,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> bool {
        self.remove_owned_cycle_rider(container_id, rider_id, false, effects)
    }

    pub(in crate::game_logic) fn unlink_owned_cycle_rider_for_kill(
        &mut self,
        container_id: ObjectId,
        rider_id: ObjectId,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> bool {
        self.remove_owned_cycle_rider(container_id, rider_id, true, effects)
    }

    fn remove_owned_cycle_rider(
        &mut self,
        container_id: ObjectId,
        rider_id: ObjectId,
        killing_passenger: bool,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> bool {
        let veterancy_health_bonus = self.veterancy_health_bonus;
        let Some((
            container_birth,
            rider_birth,
            rider_metadata,
            bike_veterancy,
            rider_has_controller,
            payload_created,
            was_moving,
            transfer_selection,
        )) = self.objects.get(&container_id).and_then(|container| {
            if container.get_template().contain_module.kind != ContainModuleKind::RiderChange
                || container.status.effectively_dead
                || !container.contained_unit_ids().contains(&rider_id)
            {
                return None;
            }
            let rider = self.objects.get(&rider_id)?;
            if rider.contained_by != Some(container_id) {
                return None;
            }
            let rider_metadata = self.equivalent_rider_change_row(container, rider).cloned();
            let transfer_selection = container.status.selected
                && container
                    .owner_player_id
                    .is_some_and(|player_id| self.is_local_player(player_id));
            Some((
                std::sync::Arc::downgrade(&container.visual_draw_identity_token),
                std::sync::Arc::downgrade(&rider.visual_draw_identity_token),
                rider_metadata,
                container.experience.level,
                rider.owner_player_id.is_some(),
                container.initial_transport_payload_created,
                container.status.moving,
                transfer_selection,
            ))
        })
        else {
            return false;
        };

        let removed = self
            .objects
            .get_mut(&container_id)
            .expect("RiderChange preflight container disappeared")
            .remove_occupant_with_partition_owner(
                rider_id,
                &mut self.ownership_events,
                &mut self.partition_manager,
            );
        debug_assert!(removed, "RiderChange preflight must make exit infallible");
        if !removed {
            return false;
        }

        if !killing_passenger {
            if !self.prepare_open_contain_removal(container_id, rider_id, effects) {
                return false;
            }
            self.play_container_exit_sound(container_id, effects);
        }
        if payload_created {
            self.play_container_on_removing_template_sounds(container_id, rider_id, effects);
            self.set_owned_passenger_held(rider_id, false, effects);
            if !self.object_birth_matches(rider_id, &rider_birth)
                || !self.object_birth_matches(container_id, &container_birth)
            {
                return false;
            }
            let container = &self.objects[&container_id];
            let airborne = container.is_above_terrain_for_exit();
            let velocity = container.transport_keep_container_velocity_on_exit()
                .then_some(container.movement.velocity);
            let aggressive = container.transport_go_aggressive_on_exit();
            let delay = container.transport_exit_delay_frames();
            let rider = self.objects.get_mut(&rider_id).unwrap();
            if airborne {
                rider.physics_motion.allow_to_fall = true;
            }
            if let Some(velocity) = velocity {
                rider.apply_motive_force(velocity * rider.physics_get_mass(), self.frame);
            }
            if aggressive && rider.has_ai_update_interface() {
                rider.set_ai_attitude(crate::game_logic::host_strategy_center::HostAiAttitude::Aggressive);
            }
            self.reset_rider_mood_check_on_exit(container_id, rider_id);
            let container = self.objects.get_mut(&container_id).unwrap();
            container.frame_exit_not_busy = self.frame.wrapping_add(delay);
            if container.contained_unit_ids().is_empty() {
                container.model_condition_bits &=
                    !(1u128 << crate::game_logic::host_enum_table_residual::loaded_model_bit());
            }
            self.refresh_battle_bus_armed_riders_weapon_set(container_id);
            self.transfer_kell_snipe_reload_from_bike(container_id, rider_id);
        }
        if let Some(rider) = self.objects.get_mut(&rider_id) {
            rider.finish_containment_reference_with_partition_owner(
                None, !killing_passenger, &mut self.partition_manager,
            );
            // CPP RiderChangeContain::onRemoving does not issue an AI order.
            // AIExitState and the exit interface own the rider's continuation.
            if rider_has_controller && rider_metadata.is_some() {
                rider.set_rider_change_veterancy_level_with_health_bonus_table(
                    bike_veterancy,
                    &veterancy_health_bonus,
                    self.locomotor_definitions.receiving(),
                    self.frame,
                );
            }
        }
        if let Some(container) = self.objects.get_mut(&container_id) {
            if let Some(row) = rider_metadata.as_ref() {
                clear_rider_change_runtime_state(container, Some(row), self.frame);
                if rider_has_controller {
                    container.set_rider_change_veterancy_level_with_health_bonus_table(
                        VeterancyLevel::Rookie,
                        &veterancy_health_bonus,
                        self.locomotor_definitions.receiving(),
                        self.frame,
                    );
                }
            }
            container.rider_change.mark_scuttled(self.frame);
            container.set_status_unselectable(true);
            container.model_condition_bits |= container
                .thing()
                .template
                .contain_module
                .rider_change_scuttle_status_mask;
            if !was_moving {
                let _ = container.apply_status_bits_upgrade_masks(&["IMMOBILE"], &[]);
            }
            if transfer_selection {
                container.deselect();
            }
        }
        if transfer_selection {
            if let Some(rider) = self.objects.get_mut(&rider_id) {
                rider.select();
            }
            if let Some(player_id) = self
                .objects
                .get(&container_id)
                .and_then(|container| container.owner_player_id)
            {
                self.admit_local_drawable_deselected(container_id);
                if self.is_local_selection_player(player_id) {
                    self.admit_local_drawable_selected(rider_id);
                }
                if let Some(player) = self.players.get_mut(&player_id) {
                    player.selected_objects.retain(|id| *id != container_id);
                    if !player.selected_objects.contains(&rider_id) {
                        player.selected_objects.push(rider_id);
                    }
                }
            }
        }
        true
    }
}
