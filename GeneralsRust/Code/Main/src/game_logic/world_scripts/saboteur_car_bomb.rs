//! Host scripts `impl GameLogic` — `saboteur_car_bomb`.
//! Child of `world_scripts` (itself a child of `game_logic.rs`).
//! saboteur / car bomb / pilot / hive / bomb truck
#![allow(unused_imports, non_snake_case)]
use super::super::*;

/// C++ ParachuteContain default `KillWhenLandingInWaterSlop`.
const PARACHUTE_KILL_WHEN_LANDING_IN_WATER_SLOP: f32 = 10.0;

impl GameLogic {
    // -----------------------------------------------------------------------
    // GLA Hijack / ConvertToCarBomb
    // Fail-closed: not full HijackerUpdate hide-in-vehicle / WeaponSet CARBOMB matrix.
    // -----------------------------------------------------------------------

    #[cfg(test)]
    /// Host car-bomb / hijack registry.
    pub fn car_bomb_registry(&self) -> &crate::game_logic::host_car_bomb::HostCarBombRegistry {
        &self.weapons.bombs.car_bomb
    }

    #[cfg(test)]
    /// Host USA Pilot residual registry.
    pub fn usa_pilot_registry(&self) -> &crate::game_logic::host_usa_pilot::HostUsaPilotRegistry {
        &self.special_ops.unit_abilities.usa_pilot
    }

    /// C++ PilotFindVehicleUpdate::scanClosestTarget, receiving partition.
    pub(in super::super) fn try_pilot_find_vehicle(&mut self, pilot_id: ObjectId) {
        use crate::game_logic::host_usa_pilot::should_pilot_base_center_fallback;

        let Some(runtime) = self.objects.pilot_find_vehicle(pilot_id) else {
            return;
        };
        if runtime.next_wake_frame.is_none_or(|wake| wake > self.timing.frame) {
            return;
        }
        let Some(pilot) = self.objects.get(&pilot_id).filter(|pilot| pilot.is_alive()) else {
            return;
        };
        let Some(scan) = pilot.get_template().destruction.pilot_find_vehicle else {
            return;
        };
        let disabled = pilot.has_disabled_type();
        let computer_owner = self.player_owner_for_host_object(pilot).filter(|&owner| {
            pilot.has_ai_update_interface() && !self.player_is_human(owner)
        });
        // GameLogic.cpp:3715-3738 waits one frame when disabled, even when
        // the module would otherwise sleep for its configured scan interval.
        let next_wake_frame = if disabled {
            Some(self.timing.frame.saturating_add(1))
        } else {
            computer_owner.map(|_| self.timing.frame.saturating_add(scan.scan_frames.max(1)))
        };
        let active_owner =
            computer_owner.filter(|_| !disabled && pilot.ai_state() == AIState::Idle);
        let pilot_pos = pilot.get_position();
        let pilot_off_map = pilot.status.off_map;
        let can_scan = active_owner.is_some()
            && scan.scan_range > 0.0
            && self.pilot_promotion_source_owner(pilot).is_some();
        let Some(module) = self.objects.pilot_find_vehicle_mut(pilot_id) else {
            return;
        };
        module.next_wake_frame = next_wake_frame;
        let Some(owner) = active_owner else {
            return;
        };
        let did_move_to_base = runtime.did_move_to_base;

        let mut best = None;
        let range_sq = scan.scan_range * scan.scan_range;
        let mut best_distance_sq = range_sq;
        let mut player_rejects = 0;
        let mut collide_rejects = 0;
        if can_scan {
            self.partition_manager.visit_radius_coi_order(
                pilot_pos.x, pilot_pos.z, scan.scan_range, |raw| {
                    let vehicle_id = ObjectId(raw);
                    let Some(vehicle) = self.objects.get_registered(&vehicle_id) else {
                        return;
                    };
                    if vehicle_id == pilot_id
                        || !vehicle.is_kind_of(KindOf::Vehicle)
                        || !vehicle.is_alive()
                        || vehicle.status.off_map != pilot_off_map
                    {
                        return;
                    }
                    let position = vehicle.get_position();
                    let dx = position.x - pilot_pos.x;
                    let dz = position.z - pilot_pos.z;
                    let distance_sq = dx * dx + dz * dz;
                    if distance_sq >= range_sq
                        || vehicle.active_body_ledger.health.current < vehicle.active_body_ledger.health.maximum * scan.min_health
                    {
                        return;
                    }
                    if self.player_owner_for_host_object(vehicle) != Some(owner) {
                        player_rejects += 1;
                        return;
                    }
                    if self.pilot_promotion_target_controller(vehicle) != Some(owner)
                        || !self.vehicle_is_grounded_for_pilot(vehicle)
                    {
                        collide_rejects += 1;
                        return;
                    }
                    // SimpleObjectIterator prepends each COI candidate and its
                    // sorted mode preserves the resulting order at equal distance.
                    if distance_sq <= best_distance_sq {
                        best_distance_sq = distance_sq;
                        best = Some((vehicle_id, position));
                    }
                },
            );
        }
        for _ in 0..collide_rejects {
            self.special_ops.unit_abilities.usa_pilot.record_find_vehicle_collide_reject();
        }
        for _ in 0..player_rejects {
            self.special_ops.unit_abilities.usa_pilot.record_find_vehicle_player_reject();
        }

        if let Some((vehicle_id, vehicle_pos)) = best {
            // The actual Enter arrival revalidates the pilot's collision action.
            // C++ clears m_didMoveToBase when a vehicle target is found.
            if let Some(pilot) = self.objects.get_mut(&pilot_id) {
                pilot.set_target_with_operation(
                    Some(vehicle_id),
                    &mut self.events.attack_events,
                    &mut crate::game_logic::ObjectAudio::queue(&mut self.queued_audio_events),
                    self.timing.frame,
                    &mut crate::game_logic::ScriptPresentationEffects::default()
                        .reborrow_for_world(&mut self.partition_manager, &self.host_trigger_world, &self.team_factory),
                );
                pilot.set_ai_state(
                    AIState::Entering,
                    self.timing.frame,
                    &mut crate::game_logic::ObjectAudio::queue(&mut self.queued_audio_events),
                );
                pilot.motion.blocking.ignored_obstacle_id = Some(vehicle_id);
            }
            if let Some(runtime) = self.objects.pilot_find_vehicle_mut(pilot_id) {
                runtime.did_move_to_base = false;
            }
            self.path_approach_with_state_ignoring(
                pilot_id,
                vehicle_pos,
                AIState::Entering,
                Some(vehicle_id),
            );
            self.special_ops.unit_abilities.usa_pilot.record_find_vehicle_order();
            return;
        }

        // Player::getAiBaseCenter reads the exact AI controller's build-list center.
        let base_pos = self
            .behavior.ai_manager
            .ai_players
            .get(&owner)
            .and_then(crate::ai::AIPlayer::get_base_center);
        if !should_pilot_base_center_fallback(false, did_move_to_base, base_pos.is_some()) {
            return;
        }
        let Some(base_pos) = base_pos else {
            return;
        };
        if let Some(pilot) = self.objects.get_mut(&pilot_id) {
            pilot.clear_target(&mut crate::game_logic::ObjectAudio::queue(
                &mut self.queued_audio_events,
            ));
        }
        if let Some(runtime) = self.objects.pilot_find_vehicle_mut(pilot_id) {
            runtime.did_move_to_base = true;
        }
        self.path_approach_with_state(pilot_id, base_pos, AIState::Moving);
        self.special_ops.unit_abilities.usa_pilot.record_base_center_move();
    }

    /// C++ ParachuteContain::setOverrideDestination (DeliverPayload aim).
    pub fn set_parachute_override_destination(
        &mut self,
        chute_or_rider_id: ObjectId,
        dest: glam::Vec3,
    ) -> bool {
        let Some(obj) = self.objects.get_mut(&chute_or_rider_id) else {
            return false;
        };
        let has_parachute_contain = obj.thing().template.transport.contain_module.kind
            == crate::game_logic::ContainModuleKind::Parachute;
        let authored = obj
            .thing()
            .template
            .modules
            .receiving_object_definition
            .is_some();
        if !obj.is_parachuting() && !has_parachute_contain {
            if authored {
                return false;
            }
            // Bare-template fallback: allow arming on AmericaParachute even before parachuting flag.
            if !obj
                .identity
                .template_name
                .eq_ignore_ascii_case(crate::game_logic::host_car_bomb::HIJACKER_PARACHUTE_NAME)
                && !obj.identity.template_name.to_ascii_lowercase().contains("parachute")
            {
                return false;
            }
        }
        obj.set_parachute_override_destination(dest);
        self.special_ops.unit_abilities.usa_pilot.record_landing_override();
        true
    }

    #[cfg(test)]
    /// OCL_EjectPilotViaParachute residual: freefall → OpenDist open → sink to ground.
    ///
    /// AmericaParachute residual: freefall at faster rate until fallen
    /// `ParachuteOpenDist` (100), then open chute (slower sink + open audio) and
    /// pitch/roll spring-damper sway residual while open.
    ///
    /// Also drives HijackerUpdate PutInContainer AmericaParachute:
    /// chute Object sinks, riders sync position, ground collide → removeAllContained
    /// + kill chute (C++ ParachuteContain::onCollide). Empty `containCount==0`
    /// kills the chute mid-air (C++ ParachuteContain::update).
    /// Fail-closed: not full bone PARA_COG / DeliverPayload matrix.
    pub(crate) fn tick_eject_parachute(&mut self, pilot_id: ObjectId) -> generals_sim::GameLogicResult<()> {
        self.tick_eject_parachute_residual_with_effects(pilot_id, &mut Default::default())
    }

    pub(crate) fn tick_eject_parachute_residual_with_effects(
        &mut self,
        pilot_id: ObjectId,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        use crate::game_logic::host_car_bomb::HIJACKER_PARACHUTE_NAME;
        use crate::game_logic::host_usa_pilot::{
            PILOT_PARACHUTE_LAND_AUDIO, PILOT_PARACHUTE_OPEN_AUDIO, is_pilot_template,
            should_open_parachute, tick_parachute_height_with_state, tick_parachute_sway,
        };

        let Some(object) = self.objects.get(&pilot_id) else {
            return Ok(());
        };
        if !object.is_alive() || !object.is_parachuting() {
            return Ok(());
        }

        // The container drives descent. A passenger only follows its position and opening.
        if let Some(container) = object.transit.contained_by
            && let Some(chute) = self.objects.get(&container)
            && chute
                .identity
                .template_name
                .eq_ignore_ascii_case(HIJACKER_PARACHUTE_NAME)
            && chute.is_alive()
        {
            self.sync_eject_rider(
                pilot_id,
                chute.get_position(),
                chute.is_parachute_open(),
                effects,
            );
            return Ok(());
        }

        let name = object.identity.template_name.as_str();
        let is_chute = name.eq_ignore_ascii_case(HIJACKER_PARACHUTE_NAME);
        if !is_chute
            && !is_pilot_template(name)
            && !object.is_kind_of(KindOf::Infantry)
            && object.identity.object_type != ObjectType::Infantry
        {
            return Ok(());
        }

        let pos = object.get_position();
        let ground = self.terrain_ground_height_at(pos).unwrap_or(0.);
        let chute = object.status.parachute();
        let just_opened = !chute.open && should_open_parachute(chute.start_height, pos.y);
        let open = chute.open || just_opened;
        let (new_y, landed) = tick_parachute_height_with_state(pos.y, ground, open);
        // Opening seeds the sway rates. Integration starts on the next frame.
        let sway = (chute.open && !landed).then(|| {
            tick_parachute_sway(
                chute.pitch,
                chute.roll,
                chute.pitch_rate,
                chute.roll_rate,
                (new_y - ground).max(0.0),
            )
        });

        let mut destination = chute.landing_override;
        if just_opened && destination.is_none() {
            use crate::game_logic::host_ocl_special_power::find_ocl_passable_around;
            destination = find_ocl_passable_around(pos, 100.0, |p| self.parachute_open_lz_clear(p));
        }
        let (x, z, did_override_step) =
            if let Some(target) = destination.filter(|_| open && !landed) {
                use crate::game_logic::host_usa_pilot::{
                    PARACHUTE_LANDING_OVERRIDE_SPEED, step_parachute_landing_override,
                };
                step_parachute_landing_override(
                    pos.x,
                    pos.z,
                    target.x,
                    target.z,
                    PARACHUTE_LANDING_OVERRIDE_SPEED,
                )
            } else {
                (pos.x, pos.z, false)
            };
        let land_pos = Vec3::new(x, new_y, z);
        // Position callbacks may change the passenger list. On landing, release
        // the riders present at impact. In flight, sync the list after callbacks.
        let riders_to_release = (is_chute && landed).then(|| object.contained_units());
        if just_opened && let Some(object) = self.objects.get_mut(&pilot_id) {
            object.open_eject_parachute();
            if let Some(target) = destination {
                object.set_parachute_override_destination(target);
            }
        }
        if !self.set_owned_object_position_with_effects(
            pilot_id,
            land_pos,
            self.timing.frame,
            effects,
        ) {
            return Ok(());
        }
        let Some(object) = self.objects.get_mut(&pilot_id) else {
            return Ok(());
        };
        if let Some(angles) = sway {
            let chute = object.status.parachute_mut();
            (chute.pitch, chute.roll, chute.pitch_rate, chute.roll_rate) = angles;
        }

        if is_chute {
            if let Some(riders) = riders_to_release {
                self.release_eject_riders(pilot_id, &riders, land_pos, effects)?;
            } else {
                for rider in object.contained_units() {
                    self.sync_eject_rider(rider, land_pos, open, effects);
                }
            }
            self.remove_empty_eject_chute(pilot_id, effects);
        } else if landed {
            object.clear_eject_parachuting();
            self.apply_parachute_landing_legality_kill_with_effects(pilot_id, land_pos, effects)?;
            self.apply_parachute_land_ai(pilot_id, effects)?;
        }

        if just_opened {
            self.special_ops
                .unit_abilities
                .usa_pilot
                .record_parachute_open();
            self.queue_audio_event(
                AudioEventRequest::new(PILOT_PARACHUTE_OPEN_AUDIO)
                    .with_position(Vec3::new(pos.x, new_y, pos.z))
                    .with_priority(145),
            );
        }
        if sway.is_some() {
            self.special_ops
                .unit_abilities
                .usa_pilot
                .record_parachute_sway_tick();
        }
        if did_override_step {
            self.special_ops
                .unit_abilities
                .usa_pilot
                .record_landing_override_step();
        }
        if landed {
            self.special_ops
                .unit_abilities
                .usa_pilot
                .record_parachute_land();
            self.queue_audio_event(
                AudioEventRequest::new(PILOT_PARACHUTE_LAND_AUDIO)
                    .with_position(Vec3::new(pos.x, ground, pos.z))
                    .with_priority(140),
            );
        }
        Ok(())
    }

    fn sync_eject_rider(
        &mut self,
        rider_id: ObjectId,
        position: Vec3,
        open: bool,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) {
        if self.set_owned_object_position_with_effects(
            rider_id,
            position,
            self.timing.frame,
            effects,
        ) && open
            && let Some(rider) = self.objects.get_mut(&rider_id)
            && !rider.is_parachute_open()
        {
            rider.open_eject_parachute();
        }
    }

    /// ParachuteContain::onCollide removes all riders before checking landing
    /// legality. All damage callbacks must finish before any landing AI runs.
    fn release_eject_riders(
        &mut self,
        chute_id: ObjectId,
        riders: &[ObjectId],
        land_pos: Vec3,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        for &rider_id in riders {
            if let Some(chute) = self.objects.get_mut(&chute_id) {
                let _ = chute.exit_transport_with_partition_owner(
                    rider_id,
                    &mut self.events.ownership_events,
                    &mut self.partition_manager,
                );
            }
            if self.release_passenger_to_idle(rider_id).is_none() {
                continue;
            }
            if !self.set_owned_object_position_with_effects(
                rider_id,
                land_pos,
                self.timing.frame,
                effects,
            ) {
                continue;
            }
            let Some(rider) = self.objects.get_mut(&rider_id) else {
                continue;
            };
            rider.clear_eject_parachuting();
            rider.set_status_masked(false);
            rider.set_status_unselectable(false);
            rider.set_status_no_collisions(false);
            rider.stop_moving(&mut crate::game_logic::ObjectAudio::queue(
                &mut self.queued_audio_events,
            ));
            rider.targeting.target = None;
        }
        for &id in riders {
            self.apply_parachute_landing_legality_kill_with_effects(id, land_pos, effects)?;
        }
        for &id in riders {
            self.apply_parachute_land_ai(id, effects)?;
        }
        self.weapons.bombs.car_bomb.record_airborne_parachute_land();
        Ok(())
    }

    /// ParachuteContain::update kills an empty chute even above ground, unless held.
    fn remove_empty_eject_chute(
        &mut self,
        chute_id: ObjectId,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) {
        if let Some(chute) = self.objects.get(&chute_id) {
            // Most airborne chutes have a live rider. Avoid copying the roster
            // unless removal can actually mutate it.
            let riders = chute.contained_unit_ids();
            if !riders.is_empty()
                && riders
                    .iter()
                    .all(|id| self.objects.get(id).is_some_and(|r| r.is_alive()))
            {
                return;
            }
            for id in chute.contained_units() {
                if self.objects.get(&id).is_some_and(|rider| rider.is_alive()) {
                    continue;
                }
                if let Some(chute) = self.objects.get_mut(&chute_id) {
                    let _ = chute.exit_transport_with_partition_owner(
                        id,
                        &mut self.events.ownership_events,
                        &mut self.partition_manager,
                    );
                }
                if let Some(rider) = self.objects.get(&id)
                    && rider.transit.contained_by == Some(chute_id)
                {
                    self.release_enclosed_object(rider.id);
                }
            }
        }
        if let Some(chute) = self.objects.get_mut(&chute_id) {
            if chute.status.disabled.held || !chute.contained_unit_ids().is_empty() {
                return;
            }
            chute.clear_eject_parachuting();
            chute.internal_change_health(-chute.active_body_ledger.health.current);
            chute.status.destroyed = true;
        }
        let _ = self.mark_object_for_destruction_with_effects(chute_id, None, effects);
    }

    fn apply_parachute_landing_legality_kill_with_effects(
        &mut self,
        rider_id: ObjectId,
        land_pos: Vec3,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        use crate::game_logic::host_partition_collision_physics_residual::PHYSICS_HUGE_DAMAGE_AMOUNT;
        use crate::game_logic::host_usa_pilot::HostDeathType;
        use generals_sim::pathfinding::PathfindCellType;

        let Some(rider) = self.objects.get(&rider_id) else {
            return Ok(());
        };
        if !rider.is_alive() {
            return Ok(());
        }

        let water_z = self.water_surface_at(land_pos);
        let underwater = self.is_underwater_at(land_pos);
        let water_kill = water_z.is_some_and(|wz| {
            underwater && land_pos.y <= wz + PARACHUTE_KILL_WHEN_LANDING_IN_WATER_SLOP
        });

        if water_kill {
            self.apply_settled_damage_owned_with_effects(
                rider.id,
                PHYSICS_HUGE_DAMAGE_AMOUNT,
                None,
                crate::game_logic::combat::DamageType::Water,
                HostDeathType::Flooded,
                None,
                effects,
            )?;
        }

        let still_alive = self
            .objects
            .get(&rider_id)
            .is_some_and(|r| r.is_alive() && r.active_body_ledger.health.current > 0.0);
        if !still_alive {
            let _ = self.mark_object_for_destruction_with_effects(rider_id, None, effects);
            return Ok(());
        }

        let cell = self.pathfinding_system.grid.world_to_grid(land_pos);
        let bad_cell = self.pathfinding_system.grid.is_valid_pos(cell)
            && matches!(
                self.pathfinding_system.grid.cell_type(cell),
                PathfindCellType::Cliff | PathfindCellType::Water | PathfindCellType::Impassable
            );
        let cliff_terrain = self.terrain_is_cliff_at(land_pos);
        let off_map = self.parachute_off_map(land_pos);

        if !(off_map || bad_cell || cliff_terrain) {
            return Ok(());
        }

        if let Some(r) = self.objects.get_mut(&rider_id) {
            r.internal_change_health(-r.active_body_ledger.health.current);
            r.status.destroyed = true;
        }
        let _ = self.mark_object_for_destruction_with_effects(rider_id, None, effects);
        Ok(())
    }

    fn parachute_off_map(&self, pos: Vec3) -> bool {
        pos.x < self.battle.bounds.world_min.x
            || pos.x > self.battle.bounds.world_max.x
            || pos.z < self.battle.bounds.world_min.z
            || pos.z > self.battle.bounds.world_max.z
    }

    /// C++ PartitionManager::findPositionAround clear-cell residual for chute open.
    fn parachute_open_lz_clear(&self, pos: glam::Vec3) -> bool {
        use generals_sim::pathfinding::PathfindCellType;
        if self.parachute_off_map(pos) {
            return false;
        }
        if self.is_underwater_at(pos) || self.terrain_is_cliff_at(pos) {
            return false;
        }
        let cell = self.pathfinding_system.grid.world_to_grid(pos);
        if !self.pathfinding_system.grid.is_valid_pos(cell) {
            return false;
        }
        !matches!(
            self.pathfinding_system.grid.cell_type(cell),
            PathfindCellType::Cliff | PathfindCellType::Water | PathfindCellType::Impassable
        )
    }

    /// C++ ParachuteContain::onRemoving: skirmish AI → aiHunt; else
    /// rider.producer (transport) → transport.producer (building) UseSpawnRallyPoint
    /// → DefaultProductionExitUpdate::exitObjectViaDoor; else aiIdle.
    pub(in crate::game_logic) fn apply_parachute_land_ai(
        &mut self,
        rider_id: ObjectId,
        effects: &mut ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        let Some(rider) = self
            .objects
            .get(&rider_id)
            .filter(|rider| rider.has_ai_update_interface())
        else {
            return Ok(());
        };
        let skirmish = self
            .player_owner_for_host_object(rider)
            .and_then(|player| self.roster.players.get(&player))
            .is_some_and(|player| player.map_side.is_skirmish_ai);
        if skirmish {
            self.unit_command_ai_hunt(rider_id);
            return Ok(());
        }
        let building = rider
            .work.producer_id
            .and_then(|transport| self.objects.get(&transport)?.work.producer_id);
        if let Some(building) = building.filter(|building| {
            self.objects.get(building).is_some_and(|object| {
                object
                    .thing()
                    .template
                    .construction.production_exit_metadata
                    .is_some_and(|exit| exit.use_spawn_rally_point)
            })
        }) {
            self.exit_parachute_rider_via_spawn_rally(rider_id, building, effects);
            return Ok(());
        }
        self.enter_base_ai_idle_owned(rider_id, effects).map(|_| ())
    }

    /// Source DefaultProductionExitUpdate41: one canonical pose continuation,
    /// then current producer layer/rally and the existing production path kernel.
    fn exit_parachute_rider_via_spawn_rally(
        &mut self,
        rider_id: ObjectId,
        building_id: ObjectId,
        effects: &mut ScriptPresentationEffects<'_>,
    ) {
        let Some(building) = self.objects.get(&building_id) else {
            return;
        };
        let Some(exit) = building.thing().template.construction.production_exit_metadata else {
            return;
        };
        let Some(rider) = self.objects.get(&rider_id) else {
            return;
        };
        let building_birth = std::sync::Arc::downgrade(&building.display.visual_draw_identity_token);
        let rider_birth = std::sync::Arc::downgrade(&rider.display.visual_draw_identity_token);
        let original = |world: &Self| {
            world.objects.get(&building_id).is_some_and(|object| {
                building_birth.ptr_eq(&std::sync::Arc::downgrade(
                    &object.display.visual_draw_identity_token,
                ))
            }) && world.objects.get(&rider_id).is_some_and(|object| {
                rider_birth.ptr_eq(&std::sync::Arc::downgrade(
                    &object.display.visual_draw_identity_token,
                ))
            })
        };
        let orientation = building.get_orientation();
        let p = exit.unit_create_point;
        // Same exit-offset frame as every other factory exit (production.rs,
        // spawn_scheduler.rs): INI local X forward, Y left of facing, Z up.
        let mut create =
            crate::game_logic::host_production_buildable_command_residual::transform_model_exit_offset(
                building.get_position(),
                building.thing().get_direction_vector(),
                (p[0], p[1], p[2]),
            );
        let ground = crate::game_logic::game_logic::FlightTerrainView {
            grid: &self.pathfinding_system.grid,
            logical: Some(self.services.world_services.terrain().as_ref()),
            terrain: self.battle.terrain.as_ref(),
        }
        .raw_ground(create, building.motion.surface.ground_height);
        create.y = self.pathfinding_system.grid.layer_height_unclipped(
            create,
            building.motion.pathfind_layer,
            ground,
        );
        if !self.set_owned_object_position_with_effects(rider_id, create, self.timing.frame, effects)
            || !original(self)
        {
            return;
        }
        let Some(rider) = self.objects.get_mut(&rider_id) else {
            return;
        };
        rider.set_orientation_with_partition_owner(orientation, &mut self.partition_manager);
        let Some(layer) = self.objects.get(&building_id).map(|b| b.motion.pathfind_layer) else {
            return;
        };
        self.set_parachute_pathfind_layer_owned(rider_id, layer);
        // Natural rally is queried AFTER the pose callback, and its source
        // full transform height is deliberately not snapped to the terrain.
        let Some(building) = self.objects.get(&building_id) else {
            return;
        };
        let p = exit.natural_rally_point_with_path_offset(
            generals_sim::pathfinding::PATHFIND_CELL_SIZE_F,
        );
        let natural =
            crate::game_logic::host_production_buildable_command_residual::transform_model_exit_offset(
                building.get_position(),
                building.thing().get_direction_vector(),
                (p[0], p[1], p[2]),
            );
        let custom = building
            .work.building_data
            .as_ref()
            .and_then(|data| data.rally_point);
        let Some(rider) = self.objects.get(&rider_id) else {
            return;
        };
        let ai = rider.has_ai_update_interface();
        let mut path = vec![natural];
        if ai
            && (rider.motion.locomotor.locomotor_surfaces
                & crate::game_logic::object::LOCO_SURFACE_GROUND)
                != 0
            && let Some(custom) =
                custom.and_then(|point| self.adjust_factory_exit_destination(rider_id, point))
        {
            path.push(custom)
        }
        if ai {
            if let Some(rider) = self.objects.get_mut(&rider_id) {
                rider.orders.last_command_source =
                    crate::game_logic::host_command_button_hunt::HUNT_CMD_FROM_AI;
            }
            self.follow_exit_production_path(rider_id, &path, Some(building_id));
        }
    }

    /// AutoFindHealingUpdate residual: AI idle injured USA infantry auto-scan for HealPad.
    ///
    /// Retail ModuleTag: ScanRate 1000ms → 30 frames, ScanRange 300, NeverHeal 0.85,
    /// AlwaysHeal 0.25. Templates: Pilot / Ranger / MissileDefender / Pathfinder /
    /// ColonelBurton residual. C++ human players skip; host residual: is_local → no
    /// auto-scan. Idle-only residual (AlwaysHeal busy-interrupt path fail-closed —
    /// C++ early-return makes busy path unreachable). The scan issues
    /// `aiGetHealed`, which validates the pad then enters it through AIEnter.
    pub(in super::super) fn try_auto_find_healing(&mut self, unit_id: ObjectId) {
        use crate::game_logic::host_usa_pilot::{
            AUTO_FIND_HEALING_NEVER_HEAL, AUTO_FIND_HEALING_SCAN_RANGE,
            auto_find_healing_scan_eligible, auto_find_healing_scan_frame,
            health_needs_auto_find_healing, is_auto_find_healing_target,
            is_auto_find_healing_template, is_pilot_template,
        };

        if !auto_find_healing_scan_frame(self.timing.frame) {
            return;
        }

        let snapshot = match self.objects.get(&unit_id) {
            Some(obj) if obj.is_alive() => {
                // Parachuting residual: no hospital auto-scan mid-air.
                if obj.is_parachuting() {
                    return;
                }
                let has_module = obj.plays(crate::game_logic::Role::SeeksHealing);
                let is_idle = matches!(obj.ai_state(), AIState::Idle);
                let is_ai = self
                    .player_owner_for_host_object(obj)
                    .map(|pid| !self.is_local_player(pid))
                    .unwrap_or(false);
                if !auto_find_healing_scan_eligible(has_module, true, is_idle, is_ai) {
                    return;
                }
                let max_hp = obj.active_body_ledger.max_health.max(obj.active_body_ledger.health.maximum);
                if !health_needs_auto_find_healing(
                    obj.active_body_ledger.health.current,
                    max_hp,
                    AUTO_FIND_HEALING_NEVER_HEAL,
                ) {
                    return;
                }
                (obj.get_position(), obj.plays(crate::game_logic::Role::Pilot))
            }
            _ => return,
        };
        let (unit_pos, is_pilot) = snapshot;

        // Nearest HealPad residual. C++ AutoFindHealingUpdate.cpp:139 accepts
        // only the authored KINDOF_HEAL_PAD bit — not a name/BuildingType
        // heuristic (retail TechHospital lacks the bit, so the AI must not
        // path to it as a heal target).
        // Pure residual service-target acquire (heal pad choice phase).
        let candidates: Vec<_> = self
            .objects
            .registered()
            .map(|(&hid, pad)| {
                let under_construction = pad.unfinished_for_targeting();
                let is_heal_pad = pad.is_kind_of(KindOf::HealPad);
                generals_sim::target_acquisition::AcquisitionCandidate {
                    id: hid,
                    team: pad.team,
                    position: pad.get_position(),
                    is_alive: pad.is_alive(),
                    is_neutral: pad.team == Team::Neutral,
                    under_construction,
                    // Reuse combat_kind as service-match residual for heal pads.
                    combat_kind: is_heal_pad,
                    effectively_stealthed: false,
                    is_air: false,
                    eject_invulnerable: false,
                }
            })
            .collect();
        let best = generals_sim::target_acquisition::pick_nearest_service_target(
            unit_id,
            unit_pos,
            candidates,
            AUTO_FIND_HEALING_SCAN_RANGE,
            |c| {
                // The scan itself is ownership-blind: nearest KINDOF_HEAL_PAD only.
                // canGetHealedAt/aiEnter then reject neutral, enemy, dead, or
                // under-construction pads without falling back to a farther pad.
                c.is_alive && is_auto_find_healing_target(c.combat_kind, true, true)
            },
        );

        let Some((pad_id, _, pad_pos)) = best else {
            return;
        };

        // AutoFindHealingUpdate calls `aiGetHealed` for the single nearest
        // KINDOF_HEAL_PAD.  privateGetHealed applies canGetHealedAt and then
        // aiEnter; if that nearest pad fails either gate there is no fallback
        // scan for a farther valid pad.
        if !self.can_get_healed_at(unit_id, pad_id)
            || !self.can_unit_enter_normal_target_without_capacity(unit_id, pad_id)
        {
            return;
        }
        if !self.unit_command_order_enter(unit_id, pad_id) {
            return;
        }
        self.path_approach_with_state_ignoring(
            unit_id,
            pad_pos,
            AIState::Entering,
            Some(pad_id),
        );
        if is_pilot {
            self.special_ops.unit_abilities.usa_pilot.record_auto_heal_order();
        } else {
            self.special_ops.unit_abilities.usa_pilot.record_infantry_auto_heal_order();
        }
    }

    /// Apply residual damage to an object, honoring InvulnerableTime residual.
    /// Returns (destroyed, blocked_by_invuln).
    ///
    /// Default residual class is HitStructure (non-hive path). Use
    /// [`Self::apply_host_hive_damage_with_effects`] for Stinger HiveStructureBody matrix.
    pub fn apply_host_damage(&mut self, id: ObjectId, damage: f32) -> generals_sim::GameLogicResult<(bool, bool)> {
        self.apply_host_damage_with_effects(id, damage, &mut Default::default())
    }

    pub(crate) fn apply_host_damage_with_effects(
        &mut self,
        id: ObjectId,
        damage: f32,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<(bool, bool)> {
        self.apply_host_hive_damage_with_effects(
            id,
            damage,
            crate::game_logic::host_base_defense::HostHiveDamageClass::HitStructure,
            effects,
        )
    }

    pub(crate) fn apply_host_hive_damage_with_effects(
        &mut self,
        id: ObjectId,
        damage: f32,
        class: crate::game_logic::host_base_defense::HostHiveDamageClass,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<(bool, bool)> {
        self.apply_host_hive_damage_from_with_effects(id, damage, class, None, None, effects)
    }

    /// HiveStructureBody residual with optional shooter for getClosestSlave.
    ///
    /// Live skirmish `Object::take_damage_from_typed` now runs the same
    /// propagate/swallow matrix. This API remains for
    /// tests (closest-slave / swallow stats).
    ///
    /// `shooter_xz`: world (x, z) of damage source. When set, residual damages
    /// the closest physical slave slot (C++ `getClosestSlave(shooter->pos)`).
    pub fn apply_host_hive_damage_from(
        &mut self,
        id: ObjectId,
        damage: f32,
        class: crate::game_logic::host_base_defense::HostHiveDamageClass,
        shooter_xz: Option<(f32, f32)>,
        source_id: Option<ObjectId>,
    ) -> generals_sim::GameLogicResult<(bool, bool)> {
        self.apply_host_hive_damage_from_with_effects(
            id,
            damage,
            class,
            shooter_xz,
            source_id,
            &mut Default::default(),
        )
    }

    pub(crate) fn apply_host_hive_damage_from_with_effects(
        &mut self,
        id: ObjectId,
        damage: f32,
        class: crate::game_logic::host_base_defense::HostHiveDamageClass,
        shooter_xz: Option<(f32, f32)>,
        source_id: Option<ObjectId>,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<(bool, bool)> {
        use crate::game_logic::combat::DamageType;
        use crate::game_logic::host_base_defense::HostHiveDamageClass;

        // This legacy helper accepts only the old damage class, so map it to a
        // representative native type and route through the same receiving
        // GameLogic damage owner. A position without a resolving source Object
        // intentionally cannot trigger HiveStructureBody forwarding in C++.
        let damage_type = match class {
            HostHiveDamageClass::PropagateToSlaves => DamageType::Bullet,
            HostHiveDamageClass::SwallowIfNoSlaves => DamageType::Sniper,
            HostHiveDamageClass::HitStructure => DamageType::Explosive,
        };
        let context = DamageHitContext::new(
            source_id.and_then(|source| self.objects.get(&source)),
            None,
            damage_type,
        );
        let _ = shooter_xz;
        let result = self.apply_owned_damage_with_effects(
            id,
            damage,
            source_id,
            damage_type,
            crate::game_logic::host_usa_pilot::HostDeathType::from_host_damage_type(damage_type),
            None,
            &context,
            effects,
        )?;
        let Some(result) = result else {
            return Ok((false, false));
        };
        Ok((result.destroyed, result.hp_lost == 0.0 && !result.destroyed))
    }

    /// Host bomb-truck disguise residual registry.
    pub fn bomb_truck_disguise(
        &self,
    ) -> &crate::game_logic::host_bomb_truck_disguise::HostBombTruckDisguiseRegistry {
        &self.special_ops.unit_abilities.bomb_truck_disguise
    }

    /// AutoFindRepair residual: AI idle damaged vehicles seek RepairPad / WarFactory.
    ///
    /// Fail-closed vs full AutoFindRepairUpdate INI matrix — host residual for AI only,
    /// idle damaged ground vehicles/aircraft when health < 70%.
    pub(in super::super) fn try_auto_find_repair(&mut self, unit_id: ObjectId) {
        // Throttle with healing scan cadence (30 frames).
        use crate::game_logic::host_usa_pilot::auto_find_healing_scan_frame;
        if !auto_find_healing_scan_frame(self.timing.frame) {
            return;
        }

        let snapshot = match self.objects.get(&unit_id) {
            Some(obj) if obj.is_alive() => {
                let is_vehicle = obj.is_kind_of(KindOf::Vehicle)
                    || obj.is_kind_of(KindOf::Aircraft)
                    || obj.identity.object_type == ObjectType::Vehicle
                    || obj.identity.object_type == ObjectType::Aircraft;
                if !is_vehicle || obj.is_kind_of(KindOf::Structure) {
                    return;
                }
                if !matches!(obj.ai_state(), AIState::Idle) || obj.targeting.target.is_some() {
                    return;
                }
                // Human player: no auto-seek.
                let is_ai = self
                    .player_owner_for_host_object(obj)
                    .map(|pid| !self.is_local_player(pid))
                    .unwrap_or(false);
                if !is_ai {
                    return;
                }
                let max_hp = obj.active_body_ledger.max_health.max(obj.active_body_ledger.health.maximum).max(1.0);
                let ratio = obj.active_body_ledger.health.current / max_hp;
                // Never seek above 70% (retail-ish NeverRepair).
                if ratio >= 0.70 {
                    return;
                }
                if !obj.can_move() {
                    return;
                }
                (obj.get_position(), obj.team)
            }
            _ => return,
        };
        let (unit_pos, unit_team) = snapshot;

        const SCAN_RANGE: f32 = 400.0;
        // Pure residual service-target acquire (repair pad choice phase).
        let candidates: Vec<_> = self
            .objects
            .registered()
            .map(|(&pid, pad)| {
                let authored = pad
                    .thing()
                    .template
                    .modules
                    .receiving_object_definition
                    .is_some();
                let has_authored_service = pad
                    .thing()
                    .template
                    .docking
                    .repair_dock_frames_for_full_heal
                    .is_some()
                    || pad.thing().template.docking.parking_place.is_some()
                    || pad.authors_behavior_module("RepairDockUpdate")
                    || pad.authors_behavior_module("ParkingPlaceBehavior");
                let is_pad = pad
                    .work
                    .building_data
                    .as_ref()
                    .is_some_and(|b| {
                        matches!(
                            b.building_type,
                            BuildingType::RepairPad
                                | BuildingType::WarFactory
                                | BuildingType::Airfield
                        )
                    })
                    || has_authored_service
                    || (!authored && {
                        let name = pad.identity.template_name.to_ascii_lowercase();
                        name.contains("repair")
                            || name.contains("warfactory")
                            || name.contains("war_factory")
                            || name.contains("airfield")
                            || name.contains("air_field")
                    });
                generals_sim::target_acquisition::AcquisitionCandidate {
                    id: pid,
                    team: pad.team,
                    position: pad.get_position(),
                    is_alive: pad.is_alive() && pad.is_constructed(),
                    is_neutral: pad.team == Team::Neutral,
                    under_construction: pad.status.under_construction || pad.status.sold,
                    combat_kind: is_pad,
                    effectively_stealthed: false,
                    is_air: false,
                    eject_invulnerable: false,
                }
            })
            .collect();
        let best = generals_sim::target_acquisition::pick_nearest_service_target(
            unit_id,
            unit_pos,
            candidates,
            SCAN_RANGE,
            |c| c.is_alive && c.team == unit_team && !c.under_construction && c.combat_kind,
        );
        let Some((pad_id, _, pad_pos)) = best else {
            return;
        };
        if let Some(obj) = self.objects.get_mut(&unit_id) {
            obj.set_target_with_operation(
                Some(pad_id),
                &mut self.events.attack_events,
                &mut crate::game_logic::ObjectAudio::queue(&mut self.queued_audio_events),
                self.timing.frame,
                &mut crate::game_logic::ScriptPresentationEffects::default()
                    .reborrow_for_world(&mut self.partition_manager, &self.host_trigger_world, &self.team_factory),
            );
            obj.targeting.target_location = None;
        }
        self.path_approach_with_state(unit_id, pad_pos, AIState::SeekingRepair);
    }

}
