use super::*;

/// C++ `SupplyWarehouseDockUpdate::action` action range
/// (`SupplyWarehouseDockUpdate.cpp:74-86`): the horizontal surface gap
/// between the bounding circles against one docker diameter.
fn warehouse_action_out_of_range(docker: &Object, warehouse: &Object) -> bool {
    use crate::game_logic::host_supply_gather::{host_bounding_circle_radius, warehouse_too_far_2d};
    let radius = |object: &Object| {
        let geometry = object.geometry_info();
        host_bounding_circle_radius(
            geometry.authored,
            geometry.bounding_circle_radius(),
            object.thing().geometry.radius,
        )
    };
    let a = docker.get_position();
    let b = warehouse.get_position();
    warehouse_too_far_2d((a.x, a.z), (b.x, b.z), radius(docker), radius(warehouse))
}

impl GameLogic {
    /// Apply the warehouse's cripple response before asking it for new clearance.
    /// The collector's DockingWarehouse phase starts on entry and persists while
    /// it waits for the next box, so moving the object does not change that phase.
    fn handle_crippled_warehouse_docker(
        &mut self,
        warehouse_id: ObjectId,
        collector_id: ObjectId,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<bool> {
        use crate::game_logic::host_supply_gather::{
            DockCrippleVictimAction, dock_cripple_victim_action,
        };
        let owns_crippled_dock = self.objects.get(&warehouse_id).is_some_and(|warehouse| {
            warehouse.work.docking.active_docker == Some(collector_id)
                && matches!(
                    warehouse.active_body_ledger.body_damage_state,
                    generals_sim::object::BodyDamageType::ReallyDamaged
                        | generals_sim::object::BodyDamageType::Rubble
                )
        });
        if !owns_crippled_dock {
            return Ok(false);
        }
        self.sync_host_dock_queue_cancellations_for_dock(warehouse_id);
        self.apply_pending_host_dock_cancellation_effects();
        if self
            .objects
            .get(&warehouse_id)
            .and_then(|dock| dock.work.docking.active_docker)
            != Some(collector_id)
        {
            return Ok(false);
        }

        let Some(collector) = self.objects.get(&collector_id) else {
            return Ok(false);
        };
        let inside = collector.work.supply.truck_state == SupplyTruckState::DockingWarehouse;
        let airborne = collector.is_kind_of(KindOf::Aircraft) || collector.status.airborne_target;
        match dock_cripple_victim_action(true, inside, airborne) {
            DockCrippleVictimAction::KillGround => {
                if let Some(object) = self.objects.get_mut(&collector_id) {
                    Self::mark_object_destroyed_authority_aware(
                        object,
                        None,
                        &mut self.feedback.health_events,
                    );
                }
                self.mark_object_for_destruction_with_effects(collector_id, None, effects)?;
            }
            DockCrippleVictimAction::IdleAndForceWanting => {
                self.stop_attack_decision_aware(collector_id);
                self.set_ai_state_decision_aware_with_effects(
                    collector_id,
                    AIState::Idle,
                    effects,
                )?;
                if let Some(object) = self.objects.get_mut(&collector_id) {
                    object.work.supply.force_pending = true;
                    object.work.supply.truck_state = SupplyTruckState::Wanting;
                }
            }
            DockCrippleVictimAction::None => return Ok(true),
        }
        self.release_dock_if_holder(warehouse_id, collector_id);
        Ok(true)
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn tick_gathering_support_state(
        &mut self,
        object_id: ObjectId,
        team: Team,
        owner_player_id: Option<u32>,
        position: Vec3,
        target_id: Option<ObjectId>,
        can_move: bool,
        is_alive: bool,
        dt: f32,
        tree_move_frame: u32,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        // C++ WorkerAIUpdate.cpp:283-287 — harvest path arms
        // WEAPONSET_MINE_CLEARING_DETAIL so GLA workers can be
        // diverted onto mines while ferrying.
        self.arm_worker_harvest_mine_clearing(object_id);
        // C++ ChinookAIUpdate::isAvailableForSupplying
        // (ChinookAIUpdate.cpp:982-991): loaded / enter-exit
        // pending Chinooks must not auto-dock warehouses.
        if !self.collector_available_for_supplying(object_id) {
            self.set_ai_state_decision_aware_with_effects(object_id, AIState::Idle, effects)?;
            return Ok(());
        }

        let Some(source_id) = target_id else {
            // Physical removal clears every order aimed at the warehouse.
            // Keep the collector on its route, including any partial load.
            if self.objects.get(&object_id).is_some_and(|unit| {
                unit.thing().template.docking.supply_truck_metadata.is_some()
            }) {
                return self.route_supply_wanting(
                    object_id, team, owner_player_id, position, can_move, effects,
                );
            }
            self.set_ai_state_decision_aware_with_effects(object_id, AIState::Idle, effects)?;
            return Ok(());
        };

        // Extract source state before any mutations.
        let (source_alive, source_pos, source_supplies, warehouse_boxes, source_is_warehouse, delete_when_empty) =
            self.objects
                .get(&source_id)
                .map(|s| {
                    (
                        s.is_alive(),
                        s.get_position(),
                        s.work.stored_resources.supplies,
                        s.warehouse_boxes(),
                        s.thing().template.docking.dock_kind
                            == crate::game_logic::DockKind::SupplyWarehouse,
                        s.thing().template.docking.dock_delete_when_empty,
                    )
                })
                .unwrap_or((false, position, 0, 0, false, false));

        if !source_alive {
            // C++ dock session ends → WANTING. Cargo banks first.
            self.route_supply_wanting(object_id, team, owner_player_id, position, can_move, effects)?;
            return Ok(());
        }

        let collector_metadata = self
            .objects
            .get(&object_id)
            .and_then(|object| object.thing().template.docking.supply_truck_metadata);
        if (!source_is_warehouse || collector_metadata.is_none())
            && can_move
            && position.distance(source_pos) > INTERACT_RANGE
        {
            self.path_approach_with_state(object_id, source_pos, AIState::Gathering);
            return Ok(());
        }
        if source_is_warehouse
            && self.handle_crippled_warehouse_docker(source_id, object_id, effects)?
        {
            return Ok(());
        }
        if source_is_warehouse && !(self.try_claim_dock(source_id, object_id, effects.pristine_bones)?) {
            return Ok(());
        }

        // C++ AIDock waits for the authored warehouse action
        // delay, then SupplyWarehouseDockUpdate transfers one
        // box. Only an authored SupplyTruckAIUpdate uses this
        // path; the older generic harvest command remains intact.
        if let Some(metadata) = collector_metadata {
            let (state, next_frame) = self
                .objects
                .get(&object_id)
                .map(|object| {
                    (
                        object.work.supply.truck_state,
                        object.work.supply.next_dock_action_frame,
                    )
                })
                .unwrap_or((SupplyTruckState::Idle, 0));
            if state != SupplyTruckState::DockingWarehouse {
                let ready = self.timing.frame.saturating_add(self.box_loading_frames(&metadata));
                if let Some(object) = self.objects.get_mut(&object_id) {
                    object.work.supply.begin_loading(ready);
                }
                return Ok(());
            }
            if self.timing.frame < next_frame {
                return Ok(());
            }
        }

        let warehouse_too_far = source_is_warehouse
            && self
                .objects
                .get(&object_id)
                .zip(self.objects.get(&source_id))
                .is_some_and(|(docker, warehouse)| {
                    warehouse_action_out_of_range(docker, warehouse)
                });

        let (is_full, depleted) = if source_is_warehouse {
            let carried = self.objects.get(&object_id).map_or(0, |o| o.carried_supply_boxes());
            let Some(metadata) = collector_metadata else {
                self.release_dock_if_holder(source_id, object_id);
                return Ok(());
            };
            // C++ SupplyWarehouseDockUpdate.cpp:80-89: a stocked
            // warehouse whose docker sits outside the action range
            // burns two inclusive integer draws (x then z), teleports
            // the docker, and the failed action ends the dock session.
            if warehouse_boxes != 0 && warehouse_too_far {
                let range = crate::game_logic::host_supply_gather::WAREHOUSE_TWITCH_RANGE as i32;
                let mut new_pos = position;
                new_pos.x += self.timing.logic_random.next_int(-range, range) as f32;
                new_pos.z += self.timing.logic_random.next_int(-range, range) as f32;
                self.set_owned_object_position_with_effects(
                    object_id,
                    new_pos,
                    tree_move_frame,
                    effects,
                );
                self.release_dock_if_holder(source_id, object_id);
                self.route_supply_wanting(object_id, team, owner_player_id, new_pos, can_move, effects)?;
                return Ok(());
            }
            let (remaining, next_carried, accepted) =
                crate::game_logic::host_supply_gather::warehouse_action_transfer_one_box(
                    warehouse_boxes, carried, metadata.max_boxes,
                );
            if !accepted {
                self.release_dock_if_holder(source_id, object_id);
                self.route_supply_wanting(object_id, team, owner_player_id, position, can_move, effects)?;
                return Ok(());
            }
            // The warehouse was already debited when gainOneBox ran.
            let warehouse_maximum = self.objects.get_mut(&source_id).map(|warehouse| {
                warehouse.set_warehouse_boxes(remaining);
                warehouse.get_template().docking.dock_starting_boxes.unwrap_or(0)
            });
            let ready = self.timing.frame.saturating_add(self.box_loading_frames(&metadata));
            if let Some(collector) = self.objects.get_mut(&object_id) {
                collector.set_carried_supply_boxes(next_carried);
                collector.work.supply.next_dock_action_frame  = ready;
            }
            self.update_receiving_drawable_supply_status(
                object_id, metadata.max_boxes, next_carried, effects,
            );
            if let Some(maximum) = warehouse_maximum
                && (remaining != 0 || !delete_when_empty)
            {
                self.update_receiving_drawable_supply_status(source_id, maximum, remaining, effects);
            }
            (next_carried >= metadata.max_boxes, remaining == 0)
        } else {
            if collector_metadata.is_some() {
                self.route_supply_wanting(object_id, team, owner_player_id, position, can_move, effects)?;
                return Ok(());
            }
            let taken = (100.0 * dt) as u32;
            let mut is_full = false;
            if let Some(collector) = self.objects.get_mut(&object_id) {
                let carried = collector.work.stored_resources.supplies.saturating_add(taken).min(1000);
                collector.set_stored_supplies(carried);
                is_full = carried >= 1000;
            }
            let remaining = source_supplies.saturating_sub(taken);
            if let Some(source) = self.objects.get_mut(&source_id) {
                source.set_stored_supplies(remaining);
            }
            (is_full, remaining == 0)
        };
        if depleted && collector_metadata.is_some() {
            let scan = self
                .collector_warehouse_scan(object_id, owner_player_id)
                .unwrap_or(0.0);
            let next_dist = self
                .find_nearest_harvestable_supply_within(
                    team,
                    position,
                    Some(scan).filter(|d| *d > 0.0),
                    object_id,
                )
                .and_then(|nid| {
                    self.objects
                        .get(&nid)
                        .map(|s| s.get_position().distance(position))
                });
            let voice = self
                .objects
                .get(&object_id)
                .map(|o| o.thing().template.audio.supplies_depleted_voice.clone())
                .unwrap_or_default();
            if crate::game_logic::host_supply_gather::should_play_supplies_depleted_voice(
                next_dist, scan, &voice,
            ) {
                self.queue_audio_event(
                    crate::game_logic::AudioEventRequest::new(&voice)
                        .with_object(object_id)
                        .with_position(position)
                        .with_priority(160),
                );
            }
        }

        if depleted && (!source_is_warehouse || delete_when_empty) {
            if let Some(source) = self.objects.get_mut(&source_id) {
                Self::mark_object_destroyed_authority_aware(source, None, &mut self.feedback.health_events);
            }
            self.mark_object_for_destruction_with_effects(source_id, None, effects)?;
        }

        // C++ AIDock.cpp:585-598: the dock session ends only when a
        // scheduled action invocation returns FALSE. A successful transfer
        // always returns TRUE — even the box that fills the truck or empties
        // a non-deleting warehouse — so the session survives this tick and a
        // later invocation (after another authored SupplyWarehouseActionDelay)
        // discovers no transfer possible: the warehouse is empty or
        // gainOneBox rejects an already full truck. Only a DeleteWhenEmpty
        // warehouse fails its own final action as it destroys itself.
        let session_failed_same_tick = source_is_warehouse
            && depleted
            && delete_when_empty
            && collector_metadata.is_some();
        if session_failed_same_tick {
            self.release_dock_if_holder(source_id, object_id);
        }

        if is_full && !source_is_warehouse {
            self.begin_return_to_supply_center(
                object_id, team, owner_player_id, position, can_move, effects,
            )?;
        } else if session_failed_same_tick {
            // The last successful action ends a DeleteWhenEmpty dock session
            // immediately. Its destruction can clear the old target before
            // another warehouse action would route the partial load home.
            self.route_supply_wanting(object_id, team, owner_player_id, position, can_move, effects)?;
        }
        Ok(())
    }

    /// How long a collector takes over one box at a warehouse.
    ///
    /// One collector loads at a time, so this sets what a warehouse yields.
    /// The original gave workers almost no time here, as walking into the dock
    /// and out again held them up. Now everybody loads from the edge, and
    /// nobody may empty a warehouse faster than the quickest aircraft.
    fn box_loading_frames(&self, metadata: &crate::game_logic::SupplyTruckMetadata) -> u32 {
        const FRAMES_PER_BOX: u32 = 36;
        if !self.rules.motion_rules.enhanced() || metadata.warehouse_delay_frames == 0 {
            return metadata.warehouse_delay_frames;
        }
        // A visit lasts one step longer than there are boxes to load.
        let boxes = metadata.max_boxes.max(1) as u32;
        metadata.warehouse_delay_frames.max(FRAMES_PER_BOX * boxes / (boxes + 1))
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn tick_returning_resources_support_state(
        &mut self,
        object_id: ObjectId,
        team: Team,
        owner_player_id: Option<u32>,
        position: Vec3,
        target_id: Option<ObjectId>,
        can_move: bool,
        is_alive: bool,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        self.arm_worker_harvest_mine_clearing(object_id);
        if !self.collector_available_for_supplying(object_id) {
            self.set_ai_state_decision_aware_with_effects(object_id, AIState::Idle, effects)?;
            return Ok(());
        }
        // Deposit resources when close to a supply center.
        let refinery_id =
            self.select_supply_center_or_regroup(object_id, team, owner_player_id, position)?;

        if let Some(rid) = refinery_id {
            if !(self.try_claim_dock(rid, object_id, effects.pristine_bones)?) {
                return Ok(());
            }

            let collector_metadata = self
                .objects
                .get(&object_id)
                .and_then(|object| object.thing().template.docking.supply_truck_metadata);
            if let Some(metadata) = collector_metadata {
                let (state, next_frame) = self
                    .objects
                    .get(&object_id)
                    .map(|object| {
                        (
                            object.work.supply.truck_state,
                            object.work.supply.next_dock_action_frame,
                        )
                    })
                    .unwrap_or((SupplyTruckState::Idle, 0));
                if state != SupplyTruckState::DockingCenter {
                    if let Some(object) = self.objects.get_mut(&object_id) {
                        let ready = self.timing.frame.saturating_add(metadata.center_delay_frames);
                        object.work.supply.begin_unloading(ready);
                    }
                    return Ok(());
                }
                if self.timing.frame < next_frame {
                    return Ok(());
                }
            }
            // Even an empty carrier ends its exclusive docking session.
            let value_per_box = self.supply_box_value() as u32;
            let deposit_amount = if collector_metadata.is_some() {
                // SupplyCenterDockUpdate.cpp:79–81 invokes the Drawable
                // synchronously for each successful box loss before payout.
                let removed = self.drain_receiving_supply_boxes(object_id, effects);
                value_per_box.wrapping_mul(removed)
            } else {
                self.objects.get_mut(&object_id).map_or(0, |object| {
                    let amount = object.work.stored_resources.supplies;
                    object.set_stored_supplies(0);
                    amount
                })
            };

            // Pay Supply Lines and Worker Shoes only on a real delivery.
            // Repeating the return order with an empty carrier earns nothing.
            let (
                carrier_worker_boost,
                carrier_is_chinook,
                carrier_authored_boost,
                carrier_has_supply_lines,
            ) = self
                .objects
                .get(&object_id)
                .filter(|_| deposit_amount > 0)
                .map(|o| {
                    // C++ WorkerAIUpdate::getUpgradedSupplyBoost
                    // (WorkerAIUpdate.cpp:1376-1384): controlling
                    // player hasUpgradeComplete only. Object tags
                    // and any same Team enum leak 2v2 allies.
                                    let worker_shoes = self
                        .player_owner_for_host_object(o)
                        .and_then(|pid| self.roster.players.get(&pid))
                        .is_some_and(|p| {
                            p.has_unlocked_upgrade(
                                crate::game_logic::host_gla_worker::UPGRADE_GLA_WORKER_SHOES,
                            )
                        });
                                    // WorkerAIUpdate::getUpgradedSupplyBoost.
                                    let worker_boost = o
                                        .thing()
                                        .template
                                        .worker_upgraded_supply_boost(worker_shoes);
                    // C++ ChinookAIUpdate::getUpgradedSupplyBoost
                    // (ChinookAIUpdate.cpp:1644-1652): controlling
                    // player hasUpgradeComplete only. A same-Team
                    // ally researching the upgrade pays nothing
                    // for this carrier.
                    let supply_lines = self
                        .player_owner_for_host_object(o)
                        .and_then(|pid| self.roster.players.get(&pid))
                        .is_some_and(|p| {
                            p.has_unlocked_upgrade(
                                crate::game_logic::host_upgrades::UPGRADE_AMERICA_SUPPLY_LINES,
                            )
                        });
                    let is_chinook =
                        o.plays(crate::game_logic::Role::ChinookCollector) || o.aircraft.chinook_ai.is_some()
                            || o.is_combat_chinook_style_container();
                    let authored = o
                        .thing()
                        .template
                        .docking.supply_truck_metadata
                        .map(|m| m.upgraded_supply_boost)
                        .unwrap_or(0);
                                    (worker_boost, is_chinook, authored, supply_lines)
                })
                                .unwrap_or((0, false, 0, false));

            // C++ ChinookAIUpdate::getUpgradedSupplyBoost
            // (ChinookAIUpdate.cpp:1644-1652): the CARRIER's
            // controlling player must have completed
            // Upgrade_AmericaSupplyLines; an allied researcher
            // alone pays nothing. Trucks return 0.
            let has_supply_lines = carrier_has_supply_lines;
            let supply_lines_boost =
                crate::game_logic::host_supply_gather::collector_supply_lines_boost(
                    carrier_is_chinook,
                    carrier_authored_boost,
                    has_supply_lines,
                );
                        let boost = supply_lines_boost.saturating_add(carrier_worker_boost);
            let credited = if collector_metadata.is_some() {
                deposit_amount.wrapping_add(boost)
            } else {
                deposit_amount.saturating_add(boost)
            };
            // Credit the player (carried supplies + optional economy boost).
            // Capture the concrete owner before the mutable
            // credit so the typed event below is tied to this
            // real ReturningResources deposit, not a later
            // resource-total observation or passive income.
            // C++ SupplyCenterDockUpdate::action credits the
            // *center* controlling player, so allied drop-offs
            // pay the dock owner instead of vanishing.
            let credited_player_id = refinery_id.and_then(|rid| {
                self.objects
                    .get(&rid)
                    .and_then(|center| self.player_owner_for_host_object(center))
            });

            if credited > 0 {
                if let Some(player_id) = credited_player_id {
                    let credited_player = if let Some((player, economy_events)) =
                        self.player_and_economy_events_mut(player_id)
                    {
                        player.credit_supplies(credited, economy_events);
                        // C++ SupplyCenterDockUpdate::action:
                        // deposit(value) and ScoreKeeper::addMoneyEarned(value).
                        player.add_money_earned(credited);
                        true
                    } else {
                        false
                    };
                    if credited_player {
                        self.record_supply_dropoff_event(crate::game_logic::SupplyDropoffEvent {
                            carrier_id: object_id,
                            player_id,
                            carried_amount: deposit_amount,
                        });
                        let center_status = self
                            .objects
                            .get(&refinery_id.expect("checked above"))
                            .map(|c| (c.status.stealthed, c.status.detected));
                        let local = self
                            .roster.players
                            .get(&player_id)
                            .map(|_| self.is_local_player(player_id))
                            .unwrap_or(false);
                        let hide = center_status.is_some_and(|(stealth, detected)| {
                            crate::game_logic::host_supply_gather::hide_stealth_supply_cash(
                                stealth, local, detected,
                            )
                        });

                        if !hide && credited > 0 && self.get_draw_icon_ui() {
                            let ground_y = self.terrain_height_at(position).unwrap_or(position.y);
                            let color = self
                                .roster.players
                                .get(&player_id)
                                .map(|p| p.color_rgb)
                                .unwrap_or((0, 255, 0));
                            self.economy.income.oil_derricks.record_floating_text(
                                            crate::game_logic::host_oil_derrick::HostAutoDepositFloatingText {
                                                text: crate::game_logic::host_supply_gather::format_gui_add_cash(credited),
                                                text_key: crate::game_logic::host_supply_gather::SUPPLY_CENTER_ADD_CASH_KEY
                                                    .to_string(),
                                                position: glam::Vec3::new(position.x, ground_y, position.z),
                                                color_rgba: (
                                                    color.0,
                                                    color.1,
                                                    color.2,
                                                    crate::game_logic::host_supply_gather::SUPPLY_CENTER_FLOATING_TEXT_ALPHA,
                                                ),
                                                amount: credited,
                                                spawn_frame: self.timing.frame,
                                                source_id: object_id,
                                                is_capture_bonus: false,
                                            },
                                        );
                        }
                    }
                }
            }
            if let Some(rid) = refinery_id {
                if credited > 0 {
                    self.grant_center_temporary_stealth(rid, object_id);
                }
                self.release_dock_if_holder(rid, object_id);
            }

            if supply_lines_boost > 0 {
                #[cfg(test)] {
                self.observations.support.supply_lines_bonus_cash_total = self
                    .observations.support.supply_lines_bonus_cash_total
                    .saturating_add(supply_lines_boost);
                }
            }
                        if carrier_worker_boost > 0 {
                self.special_ops.unit_abilities.gla_worker
                                .record_shoes_drop_off_boost(carrier_worker_boost);
            }
            if deposit_amount > 0 {
                let has_supply_truck = self
                    .objects
                    .get(&object_id)
                    .is_some_and(|o| o.thing().template.docking.supply_truck_metadata.is_some());
                let source_id = (!has_supply_truck)
                    .then_some(target_id)
                    .flatten()
                    .filter(|sid| self.objects.get(sid).is_some_and(|s| s.is_alive()));
                if let Some(sid) = source_id {
                    if let Some(object) = self.objects.get_mut(&object_id) {
                        object.work.supply.truck_state = SupplyTruckState::Wanting;
                        object.work.supply.next_dock_action_frame = 0;
                    }
                    self.set_ai_state_decision_aware_with_effects(
                        object_id,
                        AIState::Gathering,
                        effects,
                    )?;
                    let warehouse = self.objects.get(&sid).is_some_and(|s| {
                        s.thing().template.docking.dock_kind == crate::game_logic::DockKind::SupplyWarehouse
                            || s.thing().template.docking.dock_delete_when_empty
                            || s.identity.template_name.to_ascii_lowercase().contains("supplypile")
                    });
                    // A warehouse PathTo already aims at the approach.
                    // A plain supply pile has no dock slots.
                    if !(self.try_claim_dock(sid, object_id, effects.pristine_bones)?) && !warehouse {
                        if let Some(dest) = self.objects.get(&sid).map(|s| s.get_position()) {
                            self.path_approach_with_state(object_id, dest, AIState::Gathering);
                        }
                    }
                } else if let Some(next) = self.find_nearest_harvestable_supply_within(
                    team,
                    position,
                    self.collector_warehouse_scan(object_id, owner_player_id),
                    object_id,
                ) {
                    let warehouse = self.objects.get(&next).is_some_and(|s| {
                        s.thing().template.docking.dock_kind == crate::game_logic::DockKind::SupplyWarehouse
                            || s.thing().template.docking.dock_delete_when_empty
                            || s.identity.template_name.to_ascii_lowercase().contains("supplypile")
                    });
                    if let Some(obj) = self.objects.get_mut(&object_id) {
                        obj.set_order_target_with_operation(
                            Some(next),
                            &mut self.events.attack_events,
                            &mut crate::game_logic::ObjectAudio::queue(
                                &mut self.queued_audio_events,
                            ),
                            self.timing.frame,
                            &mut effects.reborrow_for_world(&mut self.partition_manager, &self.host_trigger_world, &self.team_factory),
                        );
                        obj.work.supply.truck_state = SupplyTruckState::Wanting;
                        obj.work.supply.next_dock_action_frame = 0;
                    }
                    self.set_ai_state_decision_aware_with_effects(
                        object_id,
                        AIState::Gathering,
                        effects,
                    )?;
                    if warehouse {
                        let _claimed = self.try_claim_dock(next, object_id, effects.pristine_bones)?;
                    } else if let Some(dest) = self.objects.get(&next).map(|s| s.get_position()) {
                        self.path_approach_with_state(object_id, dest, AIState::Gathering);
                    }
                } else {
                    self.begin_supply_regroup(object_id, team, owner_player_id, position)?;
                }
            } else {
                // C++ action() FALSE → AIDock SUCCESS → WANTING.
                self.route_supply_wanting(object_id, team, owner_player_id, position, can_move, effects)?;
            }
        }
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn tick_docked_support_state(
        &mut self,
        object_id: ObjectId,
        ai_state: AIState,
        target_id: Option<ObjectId>,
        is_alive: bool,
        tree_move_frame: u32,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        // Aircraft parking: C++ JetTakeoffOrLandingState reserves the
        // stall-column runway and keeps the hangar when
        // KeepsParkingSpaceWhenAirborne (JetAIUpdate.cpp:1630, 897-900).
        let wants_sortie = self
            .objects
            .get(&object_id)
            .map(|o| {
                (o.is_kind_of(KindOf::Aircraft) || o.identity.object_type == ObjectType::Aircraft)
                    && (o.movement.target_position.is_some()
                        || o.targeting.target.is_some()
                        || o.targeting.target_location.is_some())
            })
            .unwrap_or(false);
        if wants_sortie {
            let _ = self.try_runway_takeoff_from_airfield_with_effects(object_id, effects);
            return Ok(());
        }
        // Prefer contained_by (authoritative residual link) over target.
        let container_id = self
            .objects
            .get(&object_id)
            .and_then(|o| o.container_id())
            .or(target_id);
        let Some(container_id) = container_id else {
            if let Some(obj) = self.objects.get_mut(&object_id) {
                let containment_actor_id = obj.id;
                Self::set_owned_containment_in_parts(
                    &mut self.objects,
                    &mut self.partition_manager,
                    &mut self.roster.ai_groups,
                    &mut self.pathfinding_system,
                    containment_actor_id,
                    None,
                    true,
                );
                let obj = self
                    .objects
                    .get_mut(&containment_actor_id)
                    .expect("containment operation preserves this birth");
                obj.clear_target(&mut crate::game_logic::ObjectAudio::queue(
                    &mut self.queued_audio_events,
                ));
            }
            return Ok(());
        };

        let Some((container_pos, container_alive, container_has_unit, station_pin, enclosing)) =
            self.objects.get(&container_id).map(|container| {
                // C++ GarrisonContain::positionObjectsAtStationGarrisonPoints:
                // non-enclosing Fire Base stays on STATION, not building center.
                let enclosing = container.is_enclosing_garrison_container();
                let station_pin = if matches!(ai_state, AIState::Garrisoned) && !enclosing {
                    container.work.building_data.as_ref().and_then(|bd| {
                        bd.garrison_point_occupant
                            .iter()
                            .enumerate()
                            .find(|(_, id)| **id == Some(object_id))
                            .and_then(|(i, _)| bd.garrison_station_points.get(i).copied())
                    })
                } else {
                    None
                };
                (
                    container
                        .transit.contained_by
                        .and_then(|outer| {
                            (self.redirected_containment_owner(outer) == container_id)
                                .then(|| self.host_object(outer).map(|host| host.get_position()))
                                .flatten()
                        })
                        .unwrap_or_else(|| container.get_position()),
                    container.is_alive(),
                    container.contained_units().contains(&object_id),
                    station_pin,
                    enclosing,
                )
            })
        else {
            if let Some(obj) = self.objects.get_mut(&object_id) {
                let containment_actor_id = obj.id;
                Self::set_owned_containment_in_parts(
                    &mut self.objects,
                    &mut self.partition_manager,
                    &mut self.roster.ai_groups,
                    &mut self.pathfinding_system,
                    containment_actor_id,
                    None,
                    true,
                );
                let obj = self
                    .objects
                    .get_mut(&containment_actor_id)
                    .expect("containment operation preserves this birth");
                obj.clear_target(&mut crate::game_logic::ObjectAudio::queue(
                    &mut self.queued_audio_events,
                ));
            }
            return Ok(());
        };

        if !container_alive || !container_has_unit {
            if let Some(obj) = self.objects.get_mut(&object_id) {
                let containment_actor_id = obj.id;
                Self::set_owned_containment_in_parts(
                    &mut self.objects,
                    &mut self.partition_manager,
                    &mut self.roster.ai_groups,
                    &mut self.pathfinding_system,
                    containment_actor_id,
                    None,
                    true,
                );
                let obj = self
                    .objects
                    .get_mut(&containment_actor_id)
                    .expect("containment operation preserves this birth");
                obj.clear_target(&mut crate::game_logic::ObjectAudio::queue(
                    &mut self.queued_audio_events,
                ));
            }
            return Ok(());
        }

        let pin_pos = station_pin.unwrap_or(container_pos);
        if let Some(obj) = self.objects.get_mut(&object_id) {
            let containment_actor_id = obj.id;
            Self::set_owned_containment_in_parts(
                &mut self.objects,
                &mut self.partition_manager,
                &mut self.roster.ai_groups,
                &mut self.pathfinding_system,
                containment_actor_id,
                Some(container_id),
                enclosing,
            );
            if !self.set_owned_object_position_with_effects(
                containment_actor_id,
                pin_pos,
                tree_move_frame,
                effects,
            ) {
                return Ok(());
            }
            let Some(obj) = self.objects.get_mut(&containment_actor_id) else {
                return Ok(());
            };
            obj.stop_moving(&mut crate::game_logic::ObjectAudio::queue(
                &mut self.queued_audio_events,
            ));
            obj.set_status_moving(false);
        }
        self.admit_object_drawable_deselection(object_id);
        Ok(())
    }
}
