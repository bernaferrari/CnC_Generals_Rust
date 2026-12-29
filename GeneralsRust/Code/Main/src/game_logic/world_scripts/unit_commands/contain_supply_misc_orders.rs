//! Order target, capture, supply, contain, weapon-set and upgrade-queue orders.

use super::*;
use generals_sim::weapon::WeaponSlotType;

impl GameLogic {
    /// Set order target (records host attack/order log).
    pub fn unit_command_set_order_target(
        &mut self,
        id: ObjectId,
        target: Option<ObjectId>,
    ) -> bool {
        let Some(unit) = self.objects.get_mut(&id) else {
            return false;
        };
        unit.set_order_target_with_operation(
            target,
            &mut self.events.attack_events,
            &mut crate::game_logic::ObjectAudio::queue(&mut self.queued_audio_events),
            self.timing.frame,
            &mut crate::game_logic::ScriptPresentationEffects::default()
                .reborrow_for_world(&mut self.partition_manager, &self.host_trigger_world, &self.team_factory),
        );
        let can_construct = unit.can_construct();
        if can_construct {
            if let Some(sid) = target {
                if let Some(st) = self.objects.get_mut(&sid) {
                    if st.status.under_construction {
                        // C++ Object::setBuilder (DozerAIUpdate.cpp:1677 / 1986).
                        st.work.construction.builder_id = Some(id);
                    }
                }
            }
        }
        true
    }

    /// Stop moving then set order target (enter/gather/dock).
    pub fn unit_command_stop_moving_order_target(
        &mut self,
        id: ObjectId,
        target: Option<ObjectId>,
    ) -> generals_sim::GameLogicResult<bool> {
        if self.unit_refuses_ai_orders(id) {
            return Ok(false);
        }
        let should_enter_idle = {
            let Some(unit) = self.objects.get_mut(&id) else {
                return Ok(false);
            };
            unit.stop_moving_for_owned_idle_entry(&mut crate::game_logic::ObjectAudio::queue(
                &mut self.queued_audio_events,
            ))
        };
        if should_enter_idle && !self.enter_base_ai_idle_owned(id, &mut Default::default())? {
            return Ok(false);
        }
        let frame = self.timing.frame;
        let Some(unit) = self.objects.get_mut(&id) else {
            return Ok(false);
        };
        unit.set_order_target_with_operation(
            target,
            &mut self.events.attack_events,
            &mut crate::game_logic::ObjectAudio::queue(&mut self.queued_audio_events),
            frame,
            &mut crate::game_logic::ScriptPresentationEffects::default()
                .reborrow_for_world(&mut self.partition_manager, &self.host_trigger_world, &self.team_factory),
        );
        Ok(true)
    }

    /// Begin the C++ `SpecialAbilityUpdate` capture intent.  This records an
    /// order and starts approach only; `markSpecialPowerTriggered` belongs to
    /// the later preparation phase once the source reaches StartAbilityRange.
    pub fn unit_command_begin_capture(&mut self, id: ObjectId, target: ObjectId) -> bool {
        let Some(unit) = self.objects.get_mut(&id) else {
            return false;
        };
        if !unit.is_alive() || !unit.can_move() {
            return false;
        }
        unit.stop_moving(&mut crate::game_logic::ObjectAudio::queue(
            &mut self.queued_audio_events,
        ));
        unit.set_order_target_with_operation(
            Some(target),
            &mut self.events.attack_events,
            &mut crate::game_logic::ObjectAudio::queue(&mut self.queued_audio_events),
            self.timing.frame,
            &mut crate::game_logic::ScriptPresentationEffects::default()
                .reborrow_for_world(&mut self.partition_manager, &self.host_trigger_world, &self.team_factory),
        );
        unit.abilities.interactions.capture_channel = None;
        unit.set_status_using_ability(false);
        unit.set_ai_state(
            AIState::Capturing,
            self.timing.frame,
            &mut crate::game_logic::ObjectAudio::queue(&mut self.queued_audio_events),
        );
        true
    }

    /// Begin a parsed Hacker Disable Building `SpecialAbilityUpdate` intent.
    ///
    /// Like capture, this records only the player-authorized target and
    /// resets an interrupted channel.  It deliberately does not spend the
    /// paired SpecialPower charge: C++ starts that reload in
    /// `startPreparation`, after the hacker reaches its authored range and
    /// finishes unpacking.
    pub fn unit_command_begin_hacker_disable_building(
        &mut self,
        id: ObjectId,
        target: ObjectId,
    ) -> bool {
        let Some(unit) = self.objects.get_mut(&id) else {
            return false;
        };
        if !unit.is_alive() {
            return false;
        }
        unit.stop_moving(&mut crate::game_logic::ObjectAudio::queue(
            &mut self.queued_audio_events,
        ));
        unit.set_order_target_with_operation(
            Some(target),
            &mut self.events.attack_events,
            &mut crate::game_logic::ObjectAudio::queue(&mut self.queued_audio_events),
            self.timing.frame,
            &mut crate::game_logic::ScriptPresentationEffects::default()
                .reborrow_for_world(&mut self.partition_manager, &self.host_trigger_world, &self.team_factory),
        );
        unit.abilities.interactions.hacker_disable_channel = Some(crate::game_logic::HackerDisableChannelState::new(
            target,
            crate::game_logic::HackerDisableChannelPhase::Approaching,
            0,
        ));
        unit.set_status_using_ability(false);
        unit.set_ai_state(
            AIState::SpecialAbility,
            self.timing.frame,
            &mut crate::game_logic::ObjectAudio::queue(&mut self.queued_audio_events),
        );
        true
    }

    /// Set AI attitude.
    pub fn unit_command_set_ai_attitude(
        &mut self,
        id: ObjectId,
        attitude: crate::game_logic::host_strategy_center::HostAiAttitude,
    ) -> bool {
        let Some(unit) = self.objects.get_mut(&id) else {
            return false;
        };
        if !unit.is_alive() {
            return false;
        }
        unit.set_ai_attitude(attitude);
        true
    }

    /// Building orientation stamp after under-construction create.
    pub fn unit_command_set_orientation(&mut self, id: ObjectId, orientation: f32) -> bool {
        let Some(unit) = self.objects.get_mut(&id) else {
            return false;
        };
        unit.set_orientation_with_partition_owner(orientation, &mut self.partition_manager);
        true
    }

    /// Set the canonical building rally point at the receiving command phase.
    pub(crate) fn unit_command_set_rally_point_with_effects(
        &mut self,
        id: ObjectId,
        location: glam::Vec3,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> bool {
        let Some(obj) = self.objects.get(&id) else {
            return false;
        };
        // C++ ACTIONTYPE_SET_RALLY_POINT: KINDOF_AUTO_RALLYPOINT only.
        if !obj.is_kind_of(crate::game_logic::KindOf::AutoRallypoint) {
            return false;
        }
        // C++ GameLogicDispatch.cpp:156-161 format(GUI:RallyPointSet, displayName).
        let display_name = obj.get_display_name();
        let from = obj.get_position();
        let grid = &self.pathfinding_system.grid;
        let mut location = location;
        let inside = self.shelter_at(id, location).and_then(|shelter| self.objects.get(&shelter));
        if let Some(shelter) = inside {
            location = shelter.get_position();
        } else if self.rules.motion_rules.enhanced() && !grid.quick_path_exists(from, location) {
            // A flag on a fence or a roof means the ground beside it.
            let clicked = grid.world_to_grid(location);
            let beside = (1..=12i32).find_map(|ring| {
                (-ring..=ring).flat_map(|a| [(a, -ring), (a, ring), (-ring, a), (ring, a)])
                    .map(|(x, y)| crate::game_logic::pathfinding::GridPos { x: clicked.x + x, y: clicked.y + y })
                    .map(|cell| glam::Vec3::new(
                        grid.origin().x + (cell.x as f32 + 0.5) * grid.grid_size(), location.y,
                        grid.origin().z + (cell.y as f32 + 0.5) * grid.grid_size(),
                    ))
                    .filter(|&spot| grid.is_valid_pos(grid.world_to_grid(spot)) && grid.quick_path_exists(from, spot))
                    .min_by(|a, b| a.distance_squared(location).total_cmp(&b.distance_squared(location)))
            });
            location = beside.unwrap_or(location);
        }
        if inside.is_none() && !grid.quick_path_exists(from, location) {
            // C++ `TheInGameUI->message("GUI:RallyPointNoPath")` fetches the
            // label from the receiving client's GameText.
            if let Some(ui) = effects.ui.as_deref_mut() {
                match ui.game_text("GUI:RallyPointNoPath") {
                    Ok(text) => ui.hud_message(&text, self.get_frame()),
                    Err(error) => log::warn!("rally point feedback: {error}"),
                }
            }
            self.play_ui_sound("UnableToSetRallyPoint");
            return false;
        }
        if let Some(ui) = effects.ui.as_deref_mut() {
            match ui.game_text("GUI:RallyPointSet") {
                Ok(template) => {
                    // C++ getDisplayName() is the template's translated label.
                    let display_name = crate::assets::ini_parser::display_label_text(
                        &display_name,
                        |label| ui.game_text(label).unwrap_or_else(|_| label.to_string()),
                    );
                    let formatted = format_rally_point_set_message(&template, &display_name);
                    ui.hud_message(&formatted, self.get_frame());
                }
                Err(error) => log::warn!("rally point feedback: {error}"),
            }
        }
        self.play_ui_sound("RallyPointSet");
        // C++ GameLogicDispatch.cpp:177-183 resolves and updates the winning
        // ExitInterface only after the feedback/UI/audio side effects above.
        if let Some(obj) = self.objects.get_mut(&id) {
            obj.set_rally_point_for_exit(location);
        } else {
            return false;
        }
        true
    }

    #[cfg(test)]
    /// Return-supplies order target + ReturningResources state.
    pub fn unit_command_return_supplies(&mut self, id: ObjectId, supply_center: ObjectId) -> bool {
        self.unit_command_return_supplies_with_bones(id, supply_center, None)
    }

    pub(crate) fn unit_command_return_supplies_with_bones(
        &mut self,
        id: ObjectId,
        supply_center: ObjectId,
        assets: Option<&dyn crate::assets::pristine_bones::PristineBoneAssets>,
    ) -> bool {
        if !self.objects.get(&supply_center).is_some_and(|dock| dock.is_alive()) {
            return false;
        }
        self.unit_command_ai_dock_supply_center(id, supply_center, assets)
    }

    /// AIPlayer.cpp passes the resolved object to aiDock even if it is dying.
    pub(crate) fn unit_command_ai_dock_supply_center(
        &mut self,
        id: ObjectId,
        supply_center: ObjectId,
        assets: Option<&dyn crate::assets::pristine_bones::PristineBoneAssets>,
    ) -> bool {
        if self.objects.get(&supply_center).is_none() {
            return false;
        }
        if self.objects.get(&id).is_none() {
            return false;
        }
        self.cancel_dock_reservation(id);
        if let Some(unit) = self.objects.get_mut(&id) {
            unit.work.supply.choose_dock(supply_center);
            unit.set_order_target_with_operation(
                Some(supply_center),
                &mut self.events.attack_events,
                &mut crate::game_logic::ObjectAudio::queue(&mut self.queued_audio_events),
                self.timing.frame,
                &mut crate::game_logic::ScriptPresentationEffects::default()
                    .reborrow_for_world(&mut self.partition_manager, &self.host_trigger_world, &self.team_factory),
            );
            unit.set_ai_state(
                AIState::ReturningResources,
                self.timing.frame,
                &mut crate::game_logic::ObjectAudio::queue(&mut self.queued_audio_events),
            );
            unit.motion.blocking.ignored_obstacle_id = None;
        } else {
            return false;
        }
        // C++ aiDock: DockUpdate approach. Do not path at the center or ignore it.
        let _ = self.try_claim_dock(supply_center, id, assets);
        true
    }

    #[cfg(test)]
    /// C++ `SupplyTruckAIUpdate::privateDock` / `WorkerAIUpdate::privateDock`
    /// against `SupplyWarehouseDockUpdate`: remember the chosen warehouse and
    /// enter the collection loop.  This is intentionally not `Entering` — a
    /// warehouse grants supply boxes and never becomes the unit's container.
    pub fn unit_command_dock_at_supply_warehouse(
        &mut self,
        id: ObjectId,
        warehouse: ObjectId,
    ) -> bool {
        self.unit_command_dock_at_supply_warehouse_with_bones(id, warehouse, None)
    }

    pub(crate) fn unit_command_dock_at_supply_warehouse_with_bones(
        &mut self,
        id: ObjectId,
        warehouse: ObjectId,
        assets: Option<&dyn crate::assets::pristine_bones::PristineBoneAssets>,
    ) -> bool {
        self.drop_jet_targeters_on_attack_exit(id);
        if !self
            .objects
            .get(&warehouse)
            .is_some_and(|dock| dock.is_alive())
        {
            return false;
        }
        if self.objects.get(&id).is_none() {
            return false;
        }
        self.cancel_dock_reservation(id);
        if let Some(unit) = self.objects.get_mut(&id) {
            unit.stop_attack(&mut crate::game_logic::ObjectAudio::queue(
                &mut self.queued_audio_events,
            ));
            unit.work.supply.choose_dock(warehouse);
            unit.set_order_target_with_operation(
                Some(warehouse),
                &mut self.events.attack_events,
                &mut crate::game_logic::ObjectAudio::queue(&mut self.queued_audio_events),
                self.timing.frame,
                &mut crate::game_logic::ScriptPresentationEffects::default()
                    .reborrow_for_world(&mut self.partition_manager, &self.host_trigger_world, &self.team_factory),
            );
            unit.set_ai_state(
                AIState::Gathering,
                self.timing.frame,
                &mut crate::game_logic::ObjectAudio::queue(&mut self.queued_audio_events),
            );
            unit.motion.blocking.ignored_obstacle_id = None;
        } else {
            return false;
        }
        let _ = self.try_claim_dock(warehouse, id, assets);
        true
    }

    /// C++ `RailedTransportDockUpdate` dispatches through `AI_DOCK`, not the
    /// generic Enter command.  The support-state loader may ultimately use
    /// the shared containment storage, but the command and legality stay
    /// distinct so normal transports do not accidentally qualify as docks.
    pub fn unit_command_dock_at_railed_transport(
        &mut self,
        id: ObjectId,
        transport: ObjectId,
    ) -> bool {
        self.drop_jet_targeters_on_attack_exit(id);
        if self.objects.get(&id).is_none() {
            return false;
        }
        self.cancel_dock_reservation(id);
        let Some(unit) = self.objects.get_mut(&id) else {
            return false;
        };
        unit.stop_attack(&mut crate::game_logic::ObjectAudio::queue(
            &mut self.queued_audio_events,
        ));
        unit.set_order_target_with_operation(
            Some(transport),
            &mut self.events.attack_events,
            &mut crate::game_logic::ObjectAudio::queue(&mut self.queued_audio_events),
            self.timing.frame,
            &mut crate::game_logic::ScriptPresentationEffects::default()
                .reborrow_for_world(&mut self.partition_manager, &self.host_trigger_world, &self.team_factory),
        );
        unit.set_ai_state(
            AIState::Docking,
            self.timing.frame,
            &mut crate::game_logic::ObjectAudio::queue(&mut self.queued_audio_events),
        );
        true
    }

    /// C++ `RailedTransportAIUpdate::privateEvacuate` starts the dock's
    /// ordered unload; each subsequent passenger is pushed over later frames.
    pub(crate) fn railed_transport_unload_all_with_effects(
        &mut self,
        ferry_id: ObjectId,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<bool> {
        let Some(ferry) = self.objects.get(&ferry_id) else { return Ok(false) };
        if !ferry.is_railed_transport() || ferry.transit.railed_transit.in_transit || ferry.transit.railed_dock.busy() {
            return Ok(false);
        }
        let Some(config) = self.railed_dock_config(ferry_id) else { return Ok(false) };
        self.railed_dock_unload(ferry_id, config, true, effects)
            .map_err(generals_sim::GameLogicError::Configuration)?;
        Ok(true)
    }

    /// Waypoint-path prep — stop attack and clear guard anchors.
    pub fn unit_command_waypoint_path_prep(&mut self, id: ObjectId, as_team: bool) -> bool {
        self.drop_jet_targeters_on_attack_exit(id);
        let Some(unit) = self.objects.get_mut(&id) else {
            return false;
        };
        unit.stop_attack(&mut crate::game_logic::ObjectAudio::queue(
            &mut self.queued_audio_events,
        ));
        unit.set_guard_position(
            None,
            self.timing.frame,
            &mut crate::game_logic::ObjectAudio::queue(&mut self.queued_audio_events),
        );
        unit.set_guard_target(
            None,
            self.timing.frame,
            &mut crate::game_logic::ObjectAudio::queue(&mut self.queued_audio_events),
        );
        unit.end_guard_retaliate(&mut crate::game_logic::ObjectAudio::queue(
            &mut self.queued_audio_events,
        ));
        // AsTeam keeps formation identity; free follow clears it.
        if !as_team {
            unit.set_formation(0, glam::Vec2::ZERO);
        }
        true
    }

    /// Remove occupant from container (enter/exit).
    pub fn unit_command_remove_occupant(
        &mut self,
        container_id: ObjectId,
        occupant_id: ObjectId,
    ) -> generals_sim::GameLogicResult<bool> {
        self.unit_command_remove_occupant_with_effects(
            container_id,
            occupant_id,
            &mut Default::default(),
        )
    }

    pub(crate) fn unit_command_remove_occupant_with_effects(
        &mut self,
        container_id: ObjectId,
        occupant_id: ObjectId,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<bool> {
        if self.objects.get(&container_id).is_some_and(|container| {
            container.thing().template.transport.contain_module.kind == crate::game_logic::ContainModuleKind::RailedTransport
        }) {
            return self.railed_remove_contained_with_effects(container_id, occupant_id, effects)
                .map_err(generals_sim::GameLogicError::Configuration);
        }
        let is_rider_change = self.objects.get(&container_id).is_some_and(|container| {
            container.thing().template.transport.contain_module.kind
                == crate::game_logic::ContainModuleKind::RiderChange
        });
        if is_rider_change {
            // RiderChangeContain removal owns selection/veterancy/scuttle
            // ordering.  It must not be reduced to a bare Vec removal or the
            // next normal Enter would leave the old rider/container corrupted.
            return Ok(self.rider_change_remove_occupant_with_effects(
                container_id,
                occupant_id,
                effects,
            ));
        }
        let is_garrison = self
            .objects
            .get(&container_id)
            .is_some_and(|c| c.is_garrison_contain());
        let removed = self.remove_owned_occupant_with_bonus_callback(container_id, occupant_id, effects);
        if removed && is_garrison {
            self.recalc_garrison_apparent_controller(container_id)?;
        }
        Ok(removed)
    }

    /// C++ TransportContain patch 1.01: CLIFF_JUMPER + HERO/SALVAGER shot-stat copy.
    pub(crate) fn transfer_kell_snipe_reload_from_bike(
        &mut self,
        container_id: ObjectId,
        occupant_id: ObjectId,
    ) {
        use crate::game_logic::host_combat_cycle::{
            is_kell_snipe_transfer_rider, transfer_next_shot_last_fire_time,
        };
        let Some(bike_fire) = self.objects.get(&container_id).and_then(|c| {
            if !c.is_combat_cycle_style_container() {
                return None;
            }
            c.armament.secondary_weapon
                .as_deref()
                .or(c.armament.weapon.as_ref())
                .map(|w| w.last_fire_time)
        }) else {
            return;
        };
        let Some(occupant) = self.objects.get_mut(&occupant_id) else {
            return;
        };
        if !is_kell_snipe_transfer_rider(
            occupant.is_kind_of(KindOf::Hero),
            occupant.is_kind_of(KindOf::Salvager),
            &occupant.identity.template_name,
        ) {
            return;
        }
        if let Some(w) = occupant.armament.secondary_weapon.as_deref_mut() {
            transfer_next_shot_last_fire_time(bike_fire, w);
        } else if let Some(w) = occupant.armament.weapon.as_mut() {
            transfer_next_shot_last_fire_time(bike_fire, w);
        }
    }

    /// Exit-unit drop (position/contain/target/ai).
    /// C++ OpenContain::exitObjectViaDoor walks ExitStart/End; TransportContain
    /// onRemoving applies GoAggressiveOnExit. Garrison keeps drop_position.
    /// TunnelContain does not override exitObjectViaDoor — execute_exit must
    /// walk the *exit* entrance (not `contained_by` / entry) via
    /// `unit_command_exit_via_open_contain`.
    pub fn unit_command_exit_drop(
        &mut self,
        id: ObjectId,
        drop_position: glam::Vec3,
    ) -> generals_sim::GameLogicResult<bool> {
        self.unit_command_exit_drop_with_effects(id, drop_position, &mut Default::default())
    }

    pub(crate) fn unit_command_exit_drop_with_effects(
        &mut self,
        id: ObjectId,
        drop_position: glam::Vec3,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<bool> {
        let container_id = self.objects.get(&id).and_then(|u| u.transit.contained_by);
        let walk = container_id.is_some_and(|cid| {
            self.objects
                .get(&cid)
                .is_some_and(|c| !c.is_garrison_contain() && !c.is_tunnel_network_style_container())
        });
        if let (true, Some(cid)) = (walk, container_id) {
            return Ok(self.unit_command_exit_via_open_contain_with_effects(id, cid, effects));
        }
        // TransportContain::onRemoving wakes only previously idle AI, before
        // exitObjectViaDoor replaces the AI state with an exit/follow order.
        if let Some(cid) = container_id {
            self.reset_rider_mood_check_on_exit(cid, id);
        }
        let go_aggressive = container_id
            .and_then(|cid| self.objects.get(&cid))
            .is_some_and(|c| c.transport_go_aggressive_on_exit());
        let Some(unit) = self.objects.get_mut(&id) else {
            return Ok(false);
        };
        unit.stop_moving(&mut crate::game_logic::ObjectAudio::queue(
            &mut self.queued_audio_events,
        ));
        if !self.set_owned_object_position_with_effects(id, drop_position, self.timing.frame, effects) {
            return Ok(false);
        }
        let containment_actor_id = id;
        Self::set_owned_containment_in_parts(
            &mut self.objects,
            &mut self.partition_manager,
            &mut self.roster.ai_groups,
            &mut self.pathfinding_system,
            containment_actor_id,
            None,
            true,
        );
        let unit = self
            .objects
            .get_mut(&containment_actor_id)
            .expect("containment operation preserves this birth");
        unit.clear_target(&mut crate::game_logic::ObjectAudio::queue(
            &mut self.queued_audio_events,
        ));
        let needs_idle_entry = unit.ai_state() != AIState::Idle;
        let _ = unit;
        if needs_idle_entry && !self.enter_base_ai_idle_owned(id, effects)? {
            return Ok(false);
        }
        let unit = self
            .objects
            .get_mut(&id)
            .expect("owned Idle entry preserves this birth");
        if go_aggressive {
            unit.set_ai_attitude(
                crate::game_logic::host_strategy_center::HostAiAttitude::Aggressive,
            );
        }
        unit.set_status_moving(false);
        unit.set_status_attacking(false);
        let _ = unit;
        if let Some(cid) = container_id {
            self.play_container_removing_template_sounds(cid, id, effects);
        }
        Ok(true)
    }

    /// C++ OpenContain::exitObjectViaDoor — walk ExitStart/End even after
    /// `remove_occupant` cleared the container list.
    /// TunnelContain inherits this path (no override). Garrison stays burst/side.
    pub fn unit_command_exit_via_open_contain(
        &mut self,
        id: ObjectId,
        container_id: ObjectId,
    ) -> bool {
        self.with_own_services_mut(|this| {
            this.unit_command_exit_via_open_contain_with_effects(
                id,
                container_id,
                &mut Default::default(),
            )
        })
    }

    pub(crate) fn unit_command_exit_via_open_contain_with_effects(
        &mut self,
        id: ObjectId,
        container_id: ObjectId,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> bool {
        if !self.objects.contains_key(&id) || !self.objects.contains_key(&container_id) {
            return false;
        }
        if self.objects.get(&container_id).is_some_and(|container| {
            container.thing().template.transport.contain_module.kind == crate::game_logic::ContainModuleKind::RailedTransport
        }) {
            let Some(config) = self.railed_dock_config(container_id) else { return false };
            self.railed_dock_unload(container_id, config, false, effects)
                .expect("rail passenger exit requires its receiving services");
            return true;
        }
        if self
            .objects
            .get(&container_id)
            .is_some_and(|c| c.is_garrison_contain())
        {
            return false;
        }
        self.walk_unit_via_open_contain_exit_with_effects(id, container_id, effects);
        true
    }

    /// Mine-clearing weapon-set detail.
    pub fn unit_command_set_mine_clearing_detail(&mut self, id: ObjectId, enabled: bool) -> bool {
        let Some(unit) = self.objects.get_mut(&id) else {
            return false;
        };
        unit.set_weapon_condition_at_frame(8, enabled, self.timing.frame);
        true
    }

    /// Evacuate-on-stop pending flags.
    pub fn unit_command_set_pending_evacuate(
        &mut self,
        id: ObjectId,
        pending_evacuate_on_stop: bool,
        pending_exit_after_evacuate: bool,
        prep_move: bool,
    ) -> bool {
        let Some(obj) = self.objects.get_mut(&id) else {
            return false;
        };
        if prep_move && obj.transport_movement().state.is_some() {
            // AIUpdate.cpp3042–3048: clear/goal/state setters are locked,
            // but command bookkeeping still executes in its original order.
            obj.motion.blocking.num_frames_blocked = 0;
            obj.motion.blocking.is_blocked = false;
            obj.motion.blocking.is_blocked_and_stuck = false;
            return true;
        }
        let mut movement = obj.transport_movement();
        if prep_move {
            // A newly entered move state replaces any prior move-and-evacuate
            // continuation; the transport executor re-marks the continuation
            // only after its path successfully enters.
            movement.activate_team_on_evacuate = false;
        }
        if prep_move && pending_evacuate_on_stop && obj.aircraft.chinook_ai.is_none() {
            if !obj.is_mobile_for_ai_command() {
                return false;
            }
            movement.state = pending_exit_after_evacuate.then(|| {
                generals_sim::object::ai::TransportReturnState::MoveAndEvacuate {
                    origin: obj.get_position(),
                }
            });
        } else if !pending_evacuate_on_stop {
            movement.state = None;
        }
        movement.pending_evacuate = pending_evacuate_on_stop;
        movement.pending_exit = pending_exit_after_evacuate;
        if !pending_evacuate_on_stop || prep_move {
            // Arrival-gated evacuate must not inherit a prior ExitDelay stream.
            movement.pending_stream = false;
        }
        obj.set_transport_movement(movement);
        if prep_move {
            obj.clear_target(&mut crate::game_logic::ObjectAudio::queue(
                &mut self.queued_audio_events,
            ));
            obj.set_force_attack(false);
            obj.set_guard_position(
                None,
                self.timing.frame,
                &mut crate::game_logic::ObjectAudio::queue(&mut self.queued_audio_events),
            );
            obj.set_guard_target(
                None,
                self.timing.frame,
                &mut crate::game_logic::ObjectAudio::queue(&mut self.queued_audio_events),
            );
            obj.end_guard_retaliate(&mut crate::game_logic::ObjectAudio::queue(
                &mut self.queued_audio_events,
            ));
        }
        true
    }

    /// Order target + Entering state (deploy-to-garrison).
    pub fn unit_command_order_enter(&mut self, id: ObjectId, target_id: ObjectId) -> bool {
        if self.unit_refuses_ai_orders(id) {
            return false;
        }
        let Some(unit) = self.objects.get_mut(&id) else {
            return false;
        };
        unit.set_order_target_with_operation(
            Some(target_id),
            &mut self.events.attack_events,
            &mut crate::game_logic::ObjectAudio::queue(&mut self.queued_audio_events),
            self.timing.frame,
            &mut crate::game_logic::ScriptPresentationEffects::default()
                .reborrow_for_world(&mut self.partition_manager, &self.host_trigger_world, &self.team_factory),
        );
        unit.set_ai_state(
            AIState::Entering,
            self.timing.frame,
            &mut crate::game_logic::ObjectAudio::queue(&mut self.queued_audio_events),
        );
        // C++ AIEnterState::onEnter ignoreObstacle(goalObject).
        unit.motion.blocking.ignored_obstacle_id = Some(target_id);
        true
    }

    /// Set weapon-set flag.
    pub fn unit_command_set_weapon_set_flag(
        &mut self,
        id: ObjectId,
        flag: u8,
        enabled: bool,
    ) -> bool {
        let Some(unit) = self.objects.get_mut(&id) else {
            return false;
        };
        if !unit.is_alive() {
            return false;
        }
        let bit = match flag {
            0 => 3,
            1 => 8,
            2 => 7,
            3 => 6,
            _ => return false,
        };
        unit.set_weapon_condition_at_frame(bit, enabled, self.timing.frame);
        true
    }

    /// Set surrendered state.
    pub fn unit_command_set_surrendered(&mut self, id: ObjectId, surrendered: bool) -> bool {
        let Some(unit) = self.objects.get_mut(&id) else {
            return false;
        };
        if !unit.is_alive() {
            return false;
        }
        unit.set_surrendered(
            surrendered,
            &mut crate::game_logic::ObjectAudio::queue(&mut self.queued_audio_events),
        );
        true
    }

    /// Set AI state if alive.
    pub fn unit_command_set_ai_state(
        &mut self,
        id: ObjectId,
        state: AIState,
    ) -> generals_sim::GameLogicResult<bool> {
        self.unit_command_set_ai_state_with_effects(
            id,
            state,
            &mut crate::game_logic::ScriptPresentationEffects::default(),
        )
    }

    pub(crate) fn unit_command_set_ai_state_with_effects(
        &mut self,
        id: ObjectId,
        state: AIState,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<bool> {
        self.cancel_dock_reservation(id);
        if self.objects.get(&id).is_none() {
            return Ok(false);
        }
        self.set_ai_state_decision_aware_with_effects(id, state, effects)
    }

    /// Select a concrete weapon slot for a player-issued `FIRE_WEAPON` command.
    pub fn unit_command_select_weapon_slot(&mut self, id: ObjectId, slot: WeaponSlotType) -> bool {
        let Some(unit) = self.objects.get_mut(&id) else {
            return false;
        };
        if !unit.is_alive() {
            return false;
        }
        let slot = slot as u8;
        if unit.armament.slot(slot).is_none() {
            return false;
        }

        // C++ Object::doCommandButton sets a temporary weapon lock before it
        // starts the attack, so the command cannot be re-routed by auto-choose.
        unit.set_weapon_lock(slot, WeaponLockType::LockedTemporarily)
    }

    #[cfg(test)]
    /// Weapon fire at object/location.
    pub fn unit_command_fire_weapon(
        &mut self,
        id: ObjectId,
        target_object: Option<ObjectId>,
        target_location: Option<glam::Vec3>,
        max_shots_to_fire: i32,
    ) -> bool {
        let Some(unit) = self.objects.get_mut(&id) else {
            return false;
        };
        if !unit.is_alive() {
            return false;
        }

        // A new player order replaces a nested AI attack machine in retail.
        // Without clearing these ownership bits, update_combat correctly
        // defers to the nested machine, which can leave a manual TERTIARY
        // command behind an old auto-acquired target state.
        unit.set_status_aiming_weapon(false);
        unit.set_status_firing_weapon(false);
        unit.set_attack_substate(AttackSubState::AimAtTarget);

        if let Some(tid) = target_object {
            unit.set_target_with_operation(
                Some(tid),
                &mut self.events.attack_events,
                &mut crate::game_logic::ObjectAudio::queue(&mut self.queued_audio_events),
                self.timing.frame,
                &mut crate::game_logic::ScriptPresentationEffects::default()
                    .reborrow_for_world(&mut self.partition_manager, &self.host_trigger_world, &self.team_factory),
            );
            unit.set_max_shots_to_fire(max_shots_to_fire);
            true
        } else if let Some(pos) = target_location {
            unit.targeting.target = None;

            unit.set_target_location(
                Some(pos),
                self.timing.frame,
                &mut crate::game_logic::ObjectAudio::queue(&mut self.queued_audio_events),
            );
            unit.set_force_attack(true);
            unit.set_ai_state(
                AIState::AttackingGround,
                self.timing.frame,
                &mut crate::game_logic::ObjectAudio::queue(&mut self.queued_audio_events),
            );
            unit.set_max_shots_to_fire(max_shots_to_fire);
            let _ = unit;
            self.set_turret_target_position(id, Some(pos));
            true
        } else {
            false
        }
    }

    /// Infantry go-prone.
    pub fn unit_command_go_prone(&mut self, id: ObjectId, prone_secs: f32) -> bool {
        if self.unit_refuses_ai_orders(id) {
            return false;
        }
        let Some(unit) = self.objects.get_mut(&id) else {
            return false;
        };
        if !unit.is_alive() {
            return false;
        }
        if unit.is_kind_of(KindOf::Structure) || unit.is_kind_of(KindOf::Immobile) {
            return false;
        }
        let is_infantry =
            unit.is_kind_of(KindOf::Infantry) || unit.identity.object_type == ObjectType::Infantry;
        if !is_infantry {
            return false;
        }
        unit.go_prone(
            prone_secs,
            &mut crate::game_logic::ObjectAudio::queue(&mut self.queued_audio_events),
        );
        true
    }

    /// Set emoticon.
    pub fn unit_command_set_emoticon(
        &mut self,
        id: ObjectId,
        name: &str,
        duration_frames: i32,
    ) -> bool {
        let Some(unit) = self.objects.get_mut(&id) else {
            return false;
        };
        if !unit.is_alive() {
            return false;
        }
        unit.set_emoticon(name, duration_frames);
        true
    }

    #[cfg(test)]
    /// Set weapon lock.
    /// Unbound fixture lane only: PRIMARY=detonate, SECONDARY=proximity,
    /// TERTIARY=manual. Admitted DemoTrapUpdate modules observe the real
    /// selected slot on their next scheduled update instead.
    pub fn unit_command_set_weapon_lock(
        &mut self,
        id: ObjectId,
        slot: u8,
        lock_type: WeaponLockType,
    ) -> generals_sim::GameLogicResult<bool> {
        self.unit_command_set_weapon_lock_with_effects(id, slot, lock_type, &mut Default::default())
    }

    pub(crate) fn unit_command_set_weapon_lock_with_effects(
        &mut self,
        id: ObjectId,
        slot: u8,
        lock_type: WeaponLockType,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<bool> {
        let is_demo_trap = self
            .objects
            .get(&id)
            .and_then(|unit| unit.effects.mine_data.as_ref())
            .is_some_and(|md| {
                md.authored_demo_trap.is_none()
                    && matches!(
                        md.kind,
                        crate::game_logic::host_mines::HostMineKind::DemoTrap
                    )
                    && !md.detonated
            });
        let locked = {
            let Some(unit) = self.objects.get_mut(&id) else {
                return Ok(false);
            };
            if !unit.is_alive() {
                return Ok(false);
            }
            unit.set_weapon_lock(slot, lock_type)
        };
        if locked && is_demo_trap {
            use crate::game_logic::host_mines::DemoTrapMode;
            let mode = match slot {
                0 => DemoTrapMode::Detonate,
                1 => DemoTrapMode::Proximity,
                2 => DemoTrapMode::Manual,
                _ => return Ok(locked),
            };
            self.set_demo_trap_mode_with_effects(id, mode, effects)?;
        }
        Ok(locked)
    }

    /// Release weapon lock.
    pub fn unit_command_release_weapon_lock(
        &mut self,
        id: ObjectId,
        lock_type: WeaponLockType,
    ) -> bool {
        let Some(unit) = self.objects.get_mut(&id) else {
            return false;
        };
        if !unit.is_alive() {
            return false;
        }
        unit.release_weapon_lock(lock_type);
        true
    }

    #[cfg(test)]
    /// Switch weapons.
    pub fn unit_command_switch_weapons(&mut self, id: ObjectId) -> bool {
        let Some(unit) = self.objects.get_mut(&id) else {
            return false;
        };
        let candidates = match unit.armament.firing.active_weapon_slot {
            0 => [1u8, 2u8, 0u8],
            1 => [2u8, 0u8, 1u8],
            2 => [0u8, 1u8, 2u8],
            _ => [0u8, 1u8, 2u8],
        };
        let next = candidates
            .into_iter()
            .find(|slot| unit.armament.slot(*slot).is_some());
        let Some(next) = next else {
            return false;
        };
        let _ = unit.set_weapon_lock(next, WeaponLockType::LockedPermanently);
        unit.set_ai_state(
            AIState::SpecialAbility,
            self.timing.frame,
            &mut crate::game_logic::ObjectAudio::queue(&mut self.queued_audio_events),
        );
        true
    }

    /// C++ `setSpecialPowerOverridableDestination` on PUC / Spectre
    /// (SpectreGunshipUpdate.cpp:268-283).
    ///
    /// Gates: `!isDisabled()` (the whole click is dropped on a disabled ship)
    /// and gunship status `< DEPARTING`. Stores the dest on the live Object,
    /// then drives any matching `HostParticleBeamField` / the bound ship's
    /// `HostSpectreOrbitField` (and the gunship's `override_target`)
    /// immediately — not leftover-only. For the local controlling player the
    /// template's VoiceAttack plays on the ship (object id).
    pub fn unit_command_set_special_power_overridable_destination(
        &mut self,
        id: ObjectId,
        location: glam::Vec3,
    ) -> bool {
        let (producer, overridable) = {
            let Some(unit) = self.objects.get_mut(&id) else {
                return false;
            };
            // C++ :271 — `!me->isDisabled()` gates the whole click.
            if !unit.is_alive() || unit.is_disabled() {
                return false;
            }
            unit.set_special_power_overridable_destination(location, None);
            let mut overridable = true;
            if let Some(flight) = unit.abilities.powers.spectre_gunship_update.as_mut() {
                // C++ :271-281 — the click lands only while status < DEPARTING;
                // it is stored UNCLAMPED. The AttackAreaRadius -
                // TargetingReticleRadius constraint applies in the update tick
                // (constrain_override against the FIXED initial target).
                overridable = flight.status.overridable_destination_active();
                if overridable {
                    flight.override_target = location;
                }
            }
            (unit.work.producer_id, overridable)
        };
        if overridable {
            let frame = self.timing.frame;
            self.special_ops.special_power_strikes
                .apply_source_override_click(id, location, frame);
            if let Some(producer) = producer {
                if producer != id {
                    self.special_ops.special_power_strikes
                        .apply_source_override_click(producer, location, frame);
                }
            }
            // C++ :275-280 — VoiceAttack for the local controlling player.
            let local_owner = self
                .objects
                .get(&id)
                .and_then(|o| self.player_owner_for_host_object(o))
                .map(|pid| self.is_local_player(pid))
                .unwrap_or(false);
            if local_owner {
                self.queue_resolved_per_unit_sound(id, "VoiceAttack", true, false, None, 140);
            }
        }
        true
    }

    /// Queue upgrade on producer building.
    pub fn unit_command_building_add_upgrade_to_queue(
        &mut self,
        id: ObjectId,
        upgrade_name: &str,
        research_secs: f32,
        cost: Resources,
    ) -> bool {
        let object_scoped = self.is_object_scoped_upgrade(upgrade_name);
        let max_queue_entries = self
            .objects
            .get(&id)
            .map(|obj| self.production_max_queue_entries_for_object(obj))
            .unwrap_or(crate::game_logic::buildings::DEFAULT_PRODUCTION_QUEUE_LIMIT as u32);
        let Some(obj) = self.objects.get_mut(&id) else {
            return false;
        };
        // C++ ProductionUpdate::queueUpgrade OBJECT hasUpgrade / !affectedByUpgrade.
        if object_scoped && obj.refuses_object_upgrade(upgrade_name) {
            return false;
        }
        // C++ ProductionUpdate::queueUpgrade — STOP cheaters:
        // Object::canProduceUpgrade CommandSet walk.
        if !crate::game_logic::host_upgrades::object_can_produce_upgrade_receiving(
            self.definitions.object_content.receiving_module_content
                .as_ref()
                .map(|content| content.action_definitions()),
            self.definitions.player_setup.command_overrides.buttons(),
            obj,
            upgrade_name,
        ) {
            return false;
        }

        let Some(building) = obj.work.building_data.as_mut() else {
            return false;
        };
        building.add_upgrade_to_queue_with_limit(
            upgrade_name.to_string(),
            research_secs,
            cost,
            max_queue_entries,
        )
    }

    /// C++ ProductionUpdate::canQueueUpgrade — QUEUE_FULL when the producer
    /// production queue is at capacity (ControlBarCommandProcessing.cpp:505-509
    /// fires GUI:ProductionQueueFull on the click).
    pub fn producer_upgrade_queue_is_full(&self, id: ObjectId) -> bool {
        self.objects
            .get(&id)
            .map(|obj| {
                obj.work.building_data.as_ref().is_some_and(|building| {
                    (building.production_queue.len() as u32)
                        >= self.production_max_queue_entries_for_object(obj)
                })
            })
            .unwrap_or(true)
    }

    /// Remove upgrade entry from producer production queue.
    pub fn unit_command_building_remove_upgrade_from_queue(
        &mut self,
        id: ObjectId,
        upgrade_name: &str,
    ) -> bool {
        let Some(obj) = self.objects.get_mut(&id) else {
            return false;
        };
        let Some(building) = obj.work.building_data.as_mut() else {
            return false;
        };
        let before = building.production_queue.len();
        building.production_queue.retain(|item| {
            !(item.is_upgrade() && item.template_name.eq_ignore_ascii_case(upgrade_name))
        });
        building.production_queue.len() < before
    }

    /// C++ `ignoreObstacle(goalObject)` then move (DozerAIUpdate.cpp:210-211).
    pub fn unit_command_path_with_state_ignoring(
        &mut self,
        id: ObjectId,
        goal: glam::Vec3,
        state: AIState,
        ignore_obstacle: Option<ObjectId>,
    ) -> generals_sim::GameLogicResult<bool> {
        self.unit_command_path_with_state_ignoring_with_effects(
            id,
            goal,
            state,
            ignore_obstacle,
            &mut crate::game_logic::ScriptPresentationEffects::default(),
        )
    }

    pub(crate) fn unit_command_path_with_state_ignoring_with_effects(
        &mut self,
        id: ObjectId,
        goal: glam::Vec3,
        state: AIState,
        ignore_obstacle: Option<ObjectId>,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<bool> {
        if self.unit_refuses_ai_orders(id) {
            return Ok(false);
        }
        if !self.assign_unit_path_ignoring(id, goal, &[], ignore_obstacle) {
            return Ok(false);
        }
        self.cancel_dock_reservation(id);
        if self.objects.get(&id).is_none() {
            return Ok(false);
        }
        if let Some(unit) = self.objects.get_mut(&id) {
            if ignore_obstacle.is_some() {
                unit.motion.blocking.ignored_obstacle_id = ignore_obstacle;
            } else if !matches!(state, AIState::Entering) {
                unit.motion.blocking.ignored_obstacle_id = None;
            }
        }
        self.set_ai_state_decision_aware_with_effects(id, state, effects)?;
        if let Some(unit) = self.objects.get_mut(&id) {
            if !unit.movement.path.is_empty() {
                unit.set_status_moving(true);
            }
        }
        Ok(true)
    }

    /// C++ AIGroup.cpp:1711-1714 / 2057-2060 stealth mood delay for one
    /// unit: CAN_STEALTH + canAutoAcquire + not STEALTHED/DETECTED and
    /// !canAutoAcquireWhileStealthed delays the mood check by the
    /// StealthUpdate's StealthDelay plus one shared logic-stream draw
    /// `GameLogicRandomValue(0, LOGICFRAMES_PER_SECOND)` — consumed only for
    /// eligible units, in selection order.
    pub fn unit_command_apply_stealth_mood_delay(
        &mut self,
        id: ObjectId,
        now_frame: u32,
    ) -> bool {
        use game_engine::common::thing::ai_update_data::AUTO_ACQUIRE_IDLE_STEALTHED;
        let logic_random = self.timing.logic_random.clone();
        let Some(unit) = self.objects.get_mut(&id) else {
            return false;
        };
        let Some(stealth_data) = unit.stealth_update_data() else {
            return false;
        };
        let stealth_delay = stealth_data.stealth_delay_frames;
        let auto_acquire_while_stealthed = stealth_data.granted_by_special_power
            || unit.orders.auto_acquire_idle_bits & AUTO_ACQUIRE_IDLE_STEALTHED != 0;
        if unit.sensors.concealment.innate_stealth
            && unit.orders.auto_acquire_idle_bits != 0
            && !unit.status.stealthed
            && !unit.status.detected
            && !auto_acquire_while_stealthed
        {
            let random_frames =
                logic_random.next_int(0, generals_sim::time::LOGIC_HZ as i32) as u32;
            unit.orders.next_mood_check_time = now_frame
                .wrapping_add(stealth_delay)
                .wrapping_add(random_frames);
            return true;
        }
        false
    }

    /// World position probe without exposing `&Object`.
    #[inline]
    pub fn object_position(&self, id: ObjectId) -> Option<glam::Vec3> {
        self.objects.get(&id).map(|o| o.get_position())
    }

    /// Force-complete an under-construction structure (train/construct producer path).
    /// C++ completion (DozerAIUpdate.cpp:536-561 / BuildAssistant.cpp:361-418)
    /// never writes max health; persist scaffold damage.
    pub fn force_complete_construction(&mut self, id: ObjectId) -> bool {
        let Some(obj) = self.objects.get_mut(&id) else {
            return false;
        };
        obj.work.construction.percent = 1.0;
        obj.status.under_construction = false;
        true
    }

    /// Ensure barracks `building_data` for force-picked producers.
    pub fn ensure_barracks_building_data(&mut self, id: ObjectId) -> bool {
        let Some(obj) = self.objects.get_mut(&id) else {
            return false;
        };
        let need_bd = obj.work.building_data.is_none()
            || obj
                .work.building_data
                .as_ref()
                .map(|b| !matches!(b.building_type, BuildingType::Barracks))
                .unwrap_or(true);
        let name_ok = obj.identity.template_name.to_ascii_lowercase().contains("barracks")
            || obj.is_kind_of(KindOf::FSBarracks);
        if need_bd && name_ok {
            // Stamp Barracks building_data when missing/mismatched.
            obj.work.building_data = Some(Box::new(BuildingData::new(BuildingType::Barracks)));
            return true;
        }
        false
    }

    /// Force-stamp Barracks building_data when the producer is already known.
    pub fn force_ensure_barracks_building_data(&mut self, id: ObjectId) -> bool {
        let Some(obj) = self.objects.get_mut(&id) else {
            return false;
        };
        obj.work.building_data = Some(Box::new(BuildingData::new(BuildingType::Barracks)));
        obj.status.under_construction = false;
        obj.work.construction.percent = 1.0;
        true
    }

    /// Clear movement path / target on a unit.
    pub fn clear_unit_movement_path(&mut self, id: ObjectId) -> bool {
        let Some(obj) = self.objects.get_mut(&id) else {
            return false;
        };
        if obj.movement.path.is_empty() && obj.movement.target_position.is_none() {
            return false;
        }
        obj.movement.clear_path();
        obj.movement.target_position = None;
        obj.status.moving = false;
        true
    }

    /// Adjust guard radius on a unit. Returns new radius when applied.
    pub fn adjust_unit_guard_radius(&mut self, id: ObjectId, delta: f32) -> Option<f32> {
        let obj = self.objects.get_mut(&id)?;
        let guarding = matches!(
            obj.ai_state(),
            AIState::GuardingArea | AIState::GuardingObject
        ) || obj.active_guard_position().is_some()
            || obj.active_guard_target().is_some();
        if !guarding && obj.orders.guard_radius <= 0.0 {
            let base = obj.display.selection_radius.max(20.0) * 2.0;
            obj.orders.guard_radius = (base + delta).clamp(30.0, 400.0);
        } else {
            let cur = if obj.orders.guard_radius > 1.0 {
                obj.orders.guard_radius
            } else {
                obj.display.selection_radius.max(20.0) * 2.0
            };
            obj.orders.guard_radius = (cur + delta).clamp(30.0, 400.0);
        }
        Some(obj.orders.guard_radius)
    }
}
