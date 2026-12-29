// RiderChangeContain.cpp:140–322. Save data contains IDs only. While callbacks
// run, both ends of the relationship must still be the admitted roster entries.
use crate::game_logic::locomotor_bootstrap::{self, LocomotorDefinition};
use crate::game_logic::{ObjectAudio, RiderChangeRiderMetadata, ScriptPresentationEffects};
use generals_sim::object::ActorHandle;

struct CycleSeat {
    bike: ActorHandle,
    rider: ActorHandle,
}

impl CycleSeat {
    fn new(world: &GameLogic, bike: ObjectId, rider: ObjectId) -> Option<Self> {
        Some(Self {
            bike: world.objects.handle(bike)?,
            rider: world.objects.handle(rider)?,
        })
    }

    fn is_current(&self, world: &GameLogic) -> bool {
        world.objects.resolve(&self.bike).is_some() && world.objects.resolve(&self.rider).is_some()
    }
}

/// The reversible part of a RiderN row. Multiple initial passengers can
/// contribute distinct masks, even though only one locomotor is active.
struct RiderConditions {
    slot: u8,
    model: u128,
    status: u64,
    weapon_set: String,
}

impl RiderConditions {
    fn from_row(row: &RiderChangeRiderMetadata) -> Self {
        Self {
            slot: row.slot,
            model: row.model_condition_mask,
            status: row.object_status_mask,
            weapon_set: row.weapon_set.clone(),
        }
    }

    fn clear(self, bike: &mut Object, frame: u32) {
        let door = crate::game_logic::host_enum_table_residual::model_condition_bit_name_index(
            "DOOR_1_CLOSING",
        )
        .filter(|bit| *bit < 128)
        .map_or(0, |bit| 1u128 << bit);
        bike.model_condition_bits &= !(self.model | door);
        bike.rider_change.clear_masks(self.model, self.status);
        bike.mutate_rider_weapon_condition_at_frame(&self.weapon_set, false, frame);
        bike.clear_object_status_mask_bits(self.status);
        if bike.rider_change.active_slot == Some(self.slot) {
            bike.rider_change.clear_active_binding();
            bike.transit.passengers.combat_cycle_rider = 0;
        }
        if !bike.thing().template.has_receiving_weapon_sets() {
            bike.replace_weapon_set_slot(0, None);
            bike.replace_weapon_set_slot(1, None);
        }
    }
}

struct RiderHandoff {
    slot: u8,
    veterancy: VeterancyLevel,
    selection_player: Option<u32>,
}

struct RiderInstallation {
    conditions: RiderConditions,
    command_set: String,
    locomotor_set: String,
    locomotor_name: String,
    locomotor: LocomotorDefinition,
    veterancy: VeterancyLevel,
    selection_player: Option<u32>,
}

impl RiderInstallation {
    fn install(self, bike: &mut Object, frame: u32) -> RiderHandoff {
        let row = self.conditions;
        bike.model_condition_bits |= row.model;
        bike.mutate_rider_weapon_condition_at_frame(&row.weapon_set, true, frame);
        bike.apply_object_status_mask_bits(row.status);
        bike.rider_change.install_rider(
            row.slot,
            row.model,
            row.status,
            self.locomotor_set,
            self.locomotor_name,
        );
        bike.set_command_set_override(Some(self.command_set));
        if bike.status.stealthed {
            bike.set_status_detected(true);
        }
        locomotor_bootstrap::apply_host_locomotor_binding(bike, &self.locomotor);
        RiderHandoff {
            slot: row.slot,
            veterancy: self.veterancy,
            selection_player: self.selection_player,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum RiderEntry {
    InitialPayload,
    Arrival,
}

struct CycleBoarding {
    seat: CycleSeat,
    previous: smallvec::SmallVec<[ActorHandle; 1]>,
    /// A duplicate arrival repairs positioning without replaying onContaining.
    installation: Option<RiderInstallation>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum RiderExit {
    Replacement,
    Evacuation,
    Kill,
}

struct RiderDeparture {
    exit: RiderExit,
    conditions: Option<RiderConditions>,
    inherited_level: Option<VeterancyLevel>,
}

impl crate::game_logic::game_logic::host::CombatRules {
    fn set_cycle_level(&self, object: &mut Object, level: VeterancyLevel, frame: u32) {
        object.set_rider_change_veterancy_level_with_health_bonus_table(
            level,
            &self.veterancy_health_bonus,
            self.locomotor_definitions.receiving(),
            frame,
        );
    }
}

impl GameLogic {
    /// Resolve the entire set before ejecting anybody. A map reload can
    /// invalidate a saved surface binding, even if its first name survives.
    fn cycle_locomotor(
        &self,
        bike: &Object,
        row: &RiderChangeRiderMetadata,
    ) -> Option<(String, LocomotorDefinition)> {
        if !row.locomotor_set.eq_ignore_ascii_case("SET_NORMAL")
            && !row.locomotor_set.eq_ignore_ascii_case("SET_SLUGGISH")
        {
            return None;
        }
        let store = self.rules.combat_rules.locomotor_definitions.receiving();
        let set = locomotor_bootstrap::resolve_complete_host_locomotor_set(
            &row.active_locomotor_names,
            store,
        )?;
        if !set
            .representative_name
            .eq_ignore_ascii_case(row.active_locomotor_name.as_ref()?)
            || set.locomotor_surfaces != row.active_locomotor_surfaces
            || !set
                .locomotor_names
                .iter()
                .zip(&row.active_locomotor_names)
                .all(|(resolved, parsed)| resolved.eq_ignore_ascii_case(parsed))
        {
            return None;
        }
        // AIUpdate.cpp:828–853 chooses a member for the bike's current surface.
        let grid = &self.pathfinding_system.grid;
        let cell = grid.cell_type(grid.world_to_grid(bike.get_position()));
        locomotor_bootstrap::choose_host_locomotor_set_member_for_surfaces(
            &set.locomotor_names,
            locomotor_bootstrap::valid_locomotor_surfaces_for_cell_type(cell),
            store,
        )
    }

    fn plan_cycle_boarding(
        &self,
        rider_id: ObjectId,
        bike_id: ObjectId,
        entry: RiderEntry,
    ) -> Option<CycleBoarding> {
        if entry == RiderEntry::Arrival && !self.can_unit_enter_normal_target(rider_id, bike_id) {
            return None;
        }
        let seat = CycleSeat::new(self, bike_id, rider_id)?;
        let rider = self.objects.resolve(&seat.rider)?;
        let bike = self.objects.resolve(&seat.bike)?;
        // Buildings keep an independent passenger list. RiderChange owns only
        // the mobile roster and cannot safely board a structure.
        if !bike.supports_authored_rider_change_normal_enter() || bike.work.building_data.is_some()
        {
            return None;
        }
        if entry == RiderEntry::InitialPayload
            && (!bike
                .thing()
                .template
                .transport
                .contain_module
                .kind_masks_admit(rider.kind_of_cpp_mask())
                || !bike.allows_normal_enter_for_relationship(
                    self.normal_enter_relationship(rider, bike),
                ))
        {
            return None;
        }
        let row = self.equivalent_rider_change_row(bike, rider)?;
        let (locomotor_name, locomotor) = self.cycle_locomotor(bike, row)?;
        let occupants = bike.contained_unit_ids();
        let mut previous = smallvec::SmallVec::new();
        if entry == RiderEntry::Arrival && occupants.contains(&rider_id) {
            return (rider.transit.contained_by == Some(bike_id)).then_some(CycleBoarding {
                seat,
                previous,
                installation: None,
            });
        }
        if rider.transit.contained_by.is_some() {
            return None;
        }
        // createPayload accumulates its authored riders. Only a later
        // arrival evacuates them, in the order they entered.
        if entry == RiderEntry::Arrival && bike.transit.passengers.initial_transport_payload_created
        {
            for &id in occupants {
                let actor = self.objects.handle(id)?;
                let old = self.objects.resolve(&actor)?;
                if !old.is_alive() || old.transit.contained_by != Some(bike_id) {
                    return None;
                }
                self.equivalent_rider_change_row(bike, old)?;
                previous.push(actor);
            }
        }
        let selection_player = self.selected_cycle_owner(rider);
        if selection_player.is_some() && !bike.status.selected && !bike.is_selectable() {
            return None;
        }
        Some(CycleBoarding {
            seat,
            previous,
            installation: Some(RiderInstallation {
                conditions: RiderConditions::from_row(row),
                command_set: row.command_set.clone(),
                locomotor_set: row.locomotor_set.clone(),
                locomotor_name,
                locomotor,
                veterancy: rider.veterancy.experience.level,
                selection_player,
            }),
        })
    }

    pub(in crate::game_logic) fn rider_change_enter_at_arrival_with_effects(
        &mut self,
        rider_id: ObjectId,
        container_id: ObjectId,
        effects: &mut ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<bool> {
        self.rider_change_enter_with_effects(rider_id, container_id, RiderEntry::Arrival, effects)
    }

    pub(in crate::game_logic) fn rider_change_initial_payload_with_effects(
        &mut self,
        rider_id: ObjectId,
        container_id: ObjectId,
        effects: &mut ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<bool> {
        self.rider_change_enter_with_effects(
            rider_id,
            container_id,
            RiderEntry::InitialPayload,
            effects,
        )
    }

    fn rider_change_enter_with_effects(
        &mut self,
        rider_id: ObjectId,
        bike_id: ObjectId,
        entry: RiderEntry,
        effects: &mut ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<bool> {
        let Some(CycleBoarding {
            seat,
            previous,
            installation,
        }) = self.plan_cycle_boarding(rider_id, bike_id, entry)
        else {
            return Ok(false);
        };
        if installation.is_some() {
            if self.should_cancel_containment_after_booby_trap_with_effects(
                bike_id, rider_id, effects,
            )? || !seat.is_current(self)
                || previous
                    .iter()
                    .any(|actor| self.objects.resolve(actor).is_none())
            {
                return Ok(false);
            }
            for rider in previous {
                let outgoing = CycleSeat {
                    bike: seat.bike.clone(),
                    rider,
                };
                if !self.eject_cycle_rider(&outgoing, &seat.rider, effects)? {
                    return Ok(false);
                }
            }
        }
        Ok(self.board_cycle_rider(&seat, installation, effects))
    }

    fn board_cycle_rider(
        &mut self,
        seat: &CycleSeat,
        installation: Option<RiderInstallation>,
        effects: &mut ScriptPresentationEffects<'_>,
    ) -> bool {
        let bike_id = seat.bike.id();
        let rider_id = seat.rider.id();
        if installation.is_some() {
            let Some(bike) = self.objects.resolve_mut(&seat.bike) else {
                return false;
            };
            bike.transit.occupants.push(rider_id);
        }
        let Some(rider) = self.objects.resolve_mut(&seat.rider) else {
            return false;
        };
        rider.stop_moving(&mut ObjectAudio::queue(&mut self.queued_audio_events));
        rider.targeting.target = Some(bike_id);
        if installation.is_some() {
            rider.set_status_attacking(false);
            rider.targeting.target_location = None;
            rider.set_status_force_attack(false);
            self.change_owned_containment_world_membership_with_track_effects(
                rider_id, false, effects,
            );
        } else {
            Self::set_owned_containment_in_parts(
                &mut self.objects,
                &mut self.partition_manager,
                &mut self.roster.ai_groups,
                &mut self.pathfinding_system,
                rider_id,
                Some(bike_id),
                true,
            );
        }
        if !self.place_cycle_rider(seat, effects) {
            return false;
        }
        let handoff = if let Some(installation) = installation {
            let Some(bike) = self.objects.resolve_mut(&seat.bike) else {
                return false;
            };
            Some(installation.install(bike, self.timing.frame))
        } else {
            None
        };
        let Some(rider) = self.objects.resolve_mut(&seat.rider) else {
            return false;
        };
        rider.set_ai_state(
            AIState::Docked,
            self.timing.frame,
            &mut ObjectAudio::queue(&mut self.queued_audio_events),
        );
        rider.set_status_moving(false);
        let Some(handoff) = handoff else {
            rider.set_status_attacking(false);
            self.admit_object_drawable_deselection(rider_id);
            return true;
        };
        self.rules
            .combat_rules
            .set_cycle_level(rider, VeterancyLevel::Rookie, self.timing.frame);
        rider.deselect();
        self.finish_cycle_boarding(seat, handoff, effects)
    }

    fn finish_cycle_boarding(
        &mut self,
        seat: &CycleSeat,
        handoff: RiderHandoff,
        effects: &mut ScriptPresentationEffects<'_>,
    ) -> bool {
        let bike_id = seat.bike.id();
        let rider_id = seat.rider.id();
        let Some(bike) = self.objects.resolve_mut(&seat.bike) else {
            return false;
        };
        bike.transit.passengers.combat_cycle_rider = handoff.slot;
        self.rules
            .combat_rules
            .set_cycle_level(bike, handoff.veterancy, self.timing.frame);
        if handoff.selection_player.is_some() && !bike.status.selected {
            bike.select();
        }
        // TransportContain disables the rider before OpenContain links it.
        self.set_owned_passenger_held(rider_id, true, effects);
        if self.objects.resolve(&seat.bike).is_none() {
            return false;
        }
        let Some(rider) = self.objects.resolve_mut(&seat.rider) else {
            return false;
        };
        rider.finish_containment_reference_with_partition_owner(
            Some(bike_id),
            true,
            &mut self.partition_manager,
        );
        self.admit_object_drawable_deselection(rider_id);
        if let Some(player) = handoff.selection_player {
            self.transfer_cycle_selection(player, rider_id, bike_id);
        }
        true
    }

    fn place_cycle_rider(
        &mut self,
        seat: &CycleSeat,
        effects: &mut ScriptPresentationEffects<'_>,
    ) -> bool {
        let Some(bike) = self.objects.resolve(&seat.bike) else {
            return false;
        };
        let position = bike.get_position();
        self.objects.resolve(&seat.rider).is_some()
            && self.set_owned_object_position_with_effects(
                seat.rider.id(),
                position,
                self.timing.frame,
                effects,
            )
            && seat.is_current(self)
    }

    fn selected_cycle_owner(&self, object: &Object) -> Option<u32> {
        object
            .owner_player_id
            .filter(|&id| object.status.selected && self.is_local_player(id))
    }

    fn transfer_cycle_selection(&mut self, player_id: u32, from: ObjectId, to: ObjectId) {
        if self.is_local_selection_player(player_id) {
            self.admit_local_drawable_selected(to);
        }
        if let Some(player) = self.roster.players.get_mut(&player_id) {
            player.selected_objects.retain(|id| *id != from);
            if !player.selected_objects.contains(&to) {
                player.selected_objects.push(to);
            }
        }
    }

    /// Snapshot onRemoving inputs immediately before unlinking each rider.
    /// The bike's level can change between ejections of an initial payload.
    fn detach_cycle_rider(&mut self, seat: &CycleSeat, exit: RiderExit) -> Option<RiderDeparture> {
        let bike = self.objects.resolve(&seat.bike)?;
        let rider = self.objects.resolve(&seat.rider)?;
        if rider.transit.contained_by != Some(bike.id)
            || !bike.contained_unit_ids().contains(&rider.id)
        {
            return None;
        }
        let conditions = self
            .equivalent_rider_change_row(bike, rider)
            .map(RiderConditions::from_row);
        if exit == RiderExit::Replacement && conditions.is_none() {
            return None;
        }
        let inherited_level = (rider.owner_player_id.is_some() && conditions.is_some())
            .then_some(bike.veterancy.experience.level);
        self.objects
            .resolve_mut(&seat.bike)?
            .remove_occupant_with_partition_owner(
                seat.rider.id(),
                &mut self.events.ownership_events,
                &mut self.partition_manager,
            )
            .then_some(RiderDeparture {
                exit,
                conditions,
                inherited_level,
            })
    }

    fn finish_cycle_departure(&mut self, seat: &CycleSeat, departure: RiderDeparture) {
        let rules = &self.rules.combat_rules;
        if let Some(level) = departure.inherited_level
            && let Some(rider) = self.objects.resolve_mut(&seat.rider)
        {
            rules.set_cycle_level(rider, level, self.timing.frame);
        }
        if departure.exit == RiderExit::Replacement {
            self.admit_object_drawable_deselection(seat.rider.id());
        }
        if let Some(conditions) = departure.conditions
            && let Some(bike) = self.objects.resolve_mut(&seat.bike)
        {
            conditions.clear(bike, self.timing.frame);
            if departure.inherited_level.is_some() {
                self.rules.combat_rules.set_cycle_level(
                    bike,
                    VeterancyLevel::Rookie,
                    self.timing.frame,
                );
            }
        }
    }

    /// RiderChangeContain's m_containing suppresses both scuttling and
    /// transfer of the bike's selection while evacuating its old riders.
    fn eject_cycle_rider(
        &mut self,
        seat: &CycleSeat,
        incoming: &ActorHandle,
        effects: &mut ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<bool> {
        let Some(departure) = self.detach_cycle_rider(seat, RiderExit::Replacement) else {
            return Ok(false);
        };
        let id = seat.rider.id();
        let Some(rider) = self.objects.resolve_mut(&seat.rider) else {
            return Ok(false);
        };
        rider.stop_moving(&mut ObjectAudio::queue(&mut self.queued_audio_events));
        self.change_owned_containment_world_membership(id, true);
        if !self.place_cycle_rider(seat, effects) || self.objects.resolve(incoming).is_none() {
            return Ok(false);
        }

        // The original bike link is still visible to the HELD callback.
        self.set_owned_passenger_held(id, false, effects);
        if !seat.is_current(self) || self.objects.resolve(incoming).is_none() {
            return Ok(false);
        }
        self.release_enclosed_object(id);
        let Some(rider) = self.objects.resolve_mut(&seat.rider) else {
            return Ok(false);
        };
        rider.clear_target(&mut ObjectAudio::queue(&mut self.queued_audio_events));
        self.set_ai_state_decision_aware_with_effects(id, AIState::Idle, effects)?;
        if self.objects.resolve(incoming).is_none() || self.objects.resolve(&seat.bike).is_none() {
            return Ok(false);
        }
        let Some(rider) = self.objects.resolve_mut(&seat.rider) else {
            return Ok(false);
        };
        rider.set_status_moving(false);
        rider.set_status_attacking(false);
        rider.deselect();
        self.finish_cycle_departure(seat, departure);
        Ok(true)
    }

    #[cfg(test)]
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
        effects: &mut ScriptPresentationEffects<'_>,
    ) -> bool {
        self.remove_owned_cycle_rider(container_id, rider_id, RiderExit::Evacuation, effects)
    }

    pub(in crate::game_logic) fn unlink_owned_cycle_rider_for_kill(
        &mut self,
        container_id: ObjectId,
        rider_id: ObjectId,
        effects: &mut ScriptPresentationEffects<'_>,
    ) -> bool {
        self.remove_owned_cycle_rider(container_id, rider_id, RiderExit::Kill, effects)
    }

    fn remove_owned_cycle_rider(
        &mut self,
        bike_id: ObjectId,
        rider_id: ObjectId,
        exit: RiderExit,
        effects: &mut ScriptPresentationEffects<'_>,
    ) -> bool {
        let Some(seat) = CycleSeat::new(self, bike_id, rider_id) else {
            return false;
        };
        let Some(bike) = self.objects.resolve(&seat.bike) else {
            return false;
        };
        if bike.get_template().transport.contain_module.kind != ContainModuleKind::RiderChange
            || bike.status.effectively_dead
        {
            return false;
        }
        let payload_created = bike.transit.passengers.initial_transport_payload_created;
        let was_moving = bike.status.moving;
        let player = self.selected_cycle_owner(bike);
        let Some(departure) = self.detach_cycle_rider(&seat, exit) else {
            return false;
        };

        if exit == RiderExit::Evacuation {
            if !self.prepare_open_contain_removal(bike_id, rider_id, effects)
                || !seat.is_current(self)
            {
                return false;
            }
            self.play_container_exit_sound(bike_id, effects);
        }
        if payload_created && !self.release_cycle_passenger(&seat, effects) {
            return false;
        }
        let Some(rider) = self.objects.resolve_mut(&seat.rider) else {
            return false;
        };
        rider.finish_containment_reference_with_partition_owner(
            None,
            exit == RiderExit::Evacuation,
            &mut self.partition_manager,
        );
        // Ordinary exits leave continuation orders to AIExitState.
        self.finish_cycle_departure(&seat, departure);
        let Some(bike) = self.objects.resolve_mut(&seat.bike) else {
            return false;
        };
        bike.rider_change.mark_scuttled(self.timing.frame);
        bike.set_status_unselectable(true);
        bike.model_condition_bits |= bike
            .thing()
            .template
            .transport
            .contain_module
            .rider_change_scuttle_status_mask;
        if !was_moving {
            bike.apply_status_bits_upgrade_masks(&["IMMOBILE"], &[]);
        }
        if let Some(player) = player {
            bike.deselect();
            if let Some(rider) = self.objects.resolve_mut(&seat.rider) {
                rider.select();
            }
            self.admit_local_drawable_deselected(bike_id);
            self.transfer_cycle_selection(player, bike_id, rider_id);
        }
        true
    }

    fn release_cycle_passenger(
        &mut self,
        seat: &CycleSeat,
        effects: &mut ScriptPresentationEffects<'_>,
    ) -> bool {
        let bike_id = seat.bike.id();
        let rider_id = seat.rider.id();
        self.play_container_on_removing_template_sounds(bike_id, rider_id, effects);
        self.set_owned_passenger_held(rider_id, false, effects);
        let Some(bike) = self.objects.resolve(&seat.bike) else {
            return false;
        };
        let airborne = bike.is_above_terrain_for_exit();
        let velocity = bike
            .transport_keep_container_velocity_on_exit()
            .then_some(bike.movement.velocity);
        let aggressive = bike.transport_go_aggressive_on_exit();
        let delay = bike.transport_exit_delay_frames();
        let Some(rider) = self.objects.resolve_mut(&seat.rider) else {
            return false;
        };
        if airborne {
            rider.motion.physics_motion.allow_to_fall = true;
        }
        if let Some(velocity) = velocity {
            rider.apply_motive_force(velocity * rider.physics_get_mass(), self.timing.frame);
        }
        if aggressive && rider.has_ai_update_interface() {
            rider.set_ai_attitude(
                crate::game_logic::host_strategy_center::HostAiAttitude::Aggressive,
            );
        }
        self.reset_rider_mood_check_on_exit(bike_id, rider_id);
        let Some(bike) = self.objects.resolve_mut(&seat.bike) else {
            return false;
        };
        bike.transit.passengers.frame_exit_not_busy = self.timing.frame.wrapping_add(delay);
        if bike.contained_unit_ids().is_empty() {
            bike.model_condition_bits &=
                !(1u128 << crate::game_logic::host_enum_table_residual::loaded_model_bit());
        }
        self.refresh_battle_bus_armed_riders_weapon_set(bike_id);
        self.transfer_kell_snipe_reload_from_bike(bike_id, rider_id);
        true
    }
}
