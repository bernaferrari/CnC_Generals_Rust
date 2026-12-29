use super::*;

/// C++ `SupplyWarehouseDockUpdate::action` action range
/// (`SupplyWarehouseDockUpdate.cpp:74-86`): the horizontal surface gap
/// between the bounding circles against one docker diameter.
fn warehouse_action_out_of_range(docker: &Object, warehouse: &Object) -> bool {
    use crate::game_logic::host_supply_gather::{
        host_bounding_circle_radius, warehouse_too_far_2d,
    };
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

fn is_supply_chinook(obj: &Object) -> bool {
    obj.plays(crate::game_logic::Role::ChinookCollector)
        || obj.aircraft.chinook_ai.is_some()
        || obj.is_combat_chinook_style_container()
}

fn regroup_radius(object: &Object) -> f32 {
    let geometry = object.geometry_info();
    if geometry.authored {
        geometry.bounding_circle_radius()
    } else {
        object.display.selection_radius
    }
}

enum SupplyRoute {
    Wanting,
    AfterDelivery,
    Resume(ObjectId),
}

#[derive(Default)]
struct Delivery {
    carried: u32,
    supply_lines: u32,
    worker_shoes: u32,
}

impl Delivery {
    fn value(&self, boxed: bool) -> u32 {
        let bonus = self.supply_lines.saturating_add(self.worker_shoes);
        if boxed {
            self.carried.wrapping_add(bonus)
        } else {
            self.carried.saturating_add(bonus)
        }
    }
}

impl GameLogic {
    /// C++ `ChinookAIUpdate::isAvailableForSupplying` (ChinookAIUpdate.cpp:982-991).
    fn collector_available_for_supplying(&self, object_id: ObjectId) -> bool {
        let Some(obj) = self.objects.get(&object_id) else {
            return false;
        };
        let wanting = obj
            .aircraft
            .chinook_ai
            .as_ref()
            .is_some_and(|ai| ai.wanting_enter_or_exit);
        crate::game_logic::host_supply_gather::chinook_available_for_supplying(
            is_supply_chinook(obj),
            obj.contained_unit_ids().len(),
            wanting,
            obj.is_overlord_style_container(),
        )
    }

    /// C++ `WorkerAIUpdate::update` harvest branch (WorkerAIUpdate.cpp:283-287).
    fn arm_worker_harvest_mine_clearing(&mut self, object_id: ObjectId) {
        let Some(obj) = self.objects.get_mut(&object_id) else {
            return;
        };
        if obj.plays(crate::game_logic::Role::Worker) {
            obj.set_weapon_condition_at_frame(8, true, self.timing.frame);
        }
    }

    /// WorkerAIUpdate.cpp:283 and ChinookAIUpdate.cpp:982 apply on both
    /// legs of a trip. Boarding takes priority over the next dock action.
    fn prepare_supply_trip(
        &mut self,
        id: ObjectId,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<bool> {
        self.arm_worker_harvest_mine_clearing(id);
        if self.collector_available_for_supplying(id) {
            return Ok(true);
        }
        self.set_ai_state_decision_aware_with_effects(id, AIState::Idle, effects)?;
        Ok(false)
    }

    fn route_supply_wanting(
        &mut self,
        order: SupportOrder,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        use crate::game_logic::host_supply_gather::{
            WantingDockTarget, legacy_worker_supply_boxes, wanting_dock_target,
        };
        let object_id = order.object_id;
        let value_per_box = self.supply_box_value();
        let Some(obj) = self.objects.get_mut(&object_id) else {
            return Ok(());
        };
        let mut boxes = obj.carried_supply_boxes();
        if boxes <= 0 && obj.thing().template.docking.supply_truck_metadata.is_none() {
            boxes = legacy_worker_supply_boxes(obj.work.stored_resources.supplies, value_per_box);
        }
        obj.work.supply.truck_state = SupplyTruckState::Wanting;
        match wanting_dock_target(boxes) {
            WantingDockTarget::Center => self.begin_return_to_supply_center(order, effects),
            // AI-only transitions still need the dock's authored approach bones.
            WantingDockTarget::Warehouse => self.route_supply_source(
                order,
                SupplyRoute::Wanting,
                &mut crate::game_logic::ScriptPresentationEffects {
                    pristine_bones: effects.pristine_bones,
                    ..Default::default()
                },
            ),
        }
    }

    fn route_supply_source(
        &mut self,
        order: SupportOrder,
        route: SupplyRoute,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        let SupportOrder {
            object_id,
            team,
            owner_player_id,
            position,
            ..
        } = order;
        let source = match route {
            SupplyRoute::Resume(source) => source,
            _ => {
                let scan = self.collector_warehouse_scan(object_id, owner_player_id);
                let Some(next) =
                    self.find_nearest_harvestable_supply_within(team, position, scan, object_id)
                else {
                    return self.begin_supply_regroup(object_id, team, owner_player_id, position);
                };
                next
            }
        };
        let warehouse = self.objects.get(&source).is_some_and(|s| {
            let dock = &s.thing().template.docking;
            dock.dock_kind == crate::game_logic::DockKind::SupplyWarehouse
                || dock.dock_delete_when_empty
                || crate::game_logic::host_types::host_contains_ascii_ci(
                    &s.identity.template_name,
                    "supplypile",
                )
        });
        let resume = matches!(route, SupplyRoute::Resume(_));
        if let Some(obj) = self.objects.get_mut(&object_id) {
            if !resume {
                obj.set_order_target_with_operation(
                    Some(source),
                    &mut self.events.attack_events,
                    &mut crate::game_logic::ObjectAudio::queue(&mut self.queued_audio_events),
                    self.timing.frame,
                    &mut effects.reborrow_for_world(
                        &mut self.partition_manager,
                        &self.host_trigger_world,
                        &self.team_factory,
                    ),
                );
            }
            obj.work.supply.truck_state = SupplyTruckState::Wanting;
            if !matches!(route, SupplyRoute::Wanting) {
                obj.work.supply.next_dock_action_frame = 0;
            }
        }
        self.set_ai_state_decision_aware_with_effects(object_id, AIState::Gathering, effects)?;
        // A restored order may still own its dock. A new plain source
        // requires only a path, while warehouses own their approach.
        if (warehouse || resume)
            && self.try_claim_dock(source, object_id, effects.pristine_bones)?
        {
            return Ok(());
        }
        if !warehouse && let Some(dest) = self.objects.get(&source).map(Object::get_position) {
            self.path_approach_with_state(object_id, dest, AIState::Gathering);
        }
        Ok(())
    }

    /// C++ Idle `isForcedIntoWantingState` → Wanting, and Regrouping success → Wanting.
    pub(super) fn tick_supply_force_wanting(
        &mut self,
        order: SupportOrder,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        let object_id = order.object_id;
        let Some(obj) = self.objects.get(&object_id) else {
            return Ok(());
        };
        if obj.thing().template.docking.supply_truck_metadata.is_none() {
            return Ok(());
        }
        let force = obj.work.supply.force_pending;
        let state = obj.work.supply.truck_state;
        if !force && state != SupplyTruckState::Regrouping && state != SupplyTruckState::Wanting {
            return Ok(());
        }
        let still_moving = obj.status.moving || obj.movement.path_cursor.current().is_some();
        // C++ RegroupingState::update succeeds only once AI is idle.
        if still_moving {
            return Ok(());
        }
        if !self.collector_available_for_supplying(object_id) {
            if let Some(obj) = self.objects.get_mut(&object_id) {
                obj.work.supply.force_pending = false;
            }
            return Ok(());
        }
        // C++ Wanting onEnter: setForceWantingState(false) — one try.
        if let Some(obj) = self.objects.get_mut(&object_id) {
            obj.work.supply.force_pending = false;
            obj.work.supply.truck_state = SupplyTruckState::Wanting;
        }
        self.arm_worker_harvest_mine_clearing(object_id);
        self.route_supply_wanting(order, effects)
    }

    pub(in super::super) fn collector_warehouse_scan(
        &self,
        object_id: ObjectId,
        owner_player_id: Option<u32>,
    ) -> Option<f32> {
        let authored = self
            .objects
            .get(&object_id)
            .and_then(|object| object.thing().template.docking.supply_truck_metadata)
            .map(|metadata| metadata.warehouse_scan_distance)?;
        let is_computer = owner_player_id
            .is_some_and(|pid| self.behavior.ai_manager.ai_players.contains_key(&pid));
        Some(crate::game_logic::host_supply_gather::warehouse_scan_distance(authored, is_computer))
    }

    pub(in super::super) fn begin_supply_regroup(
        &mut self,
        object_id: ObjectId,
        team: Team,
        owner_player_id: Option<u32>,
        from: Vec3,
    ) -> generals_sim::GameLogicResult<()> {
        use crate::game_logic::host_repair::{DozerFindPositionQuery, find_position_around_dozer};
        use crate::game_logic::host_supply_gather::REGROUP_SUCCESS_DISTANCE_SQUARED;
        use generals_sim::pathfinding::PathfindCellType;
        // End the old leg even when the collector is already home or has no
        // building left. An idle collector can retry when a new center opens.
        if let Some(obj) = self.objects.get_mut(&object_id) {
            obj.motion.blocking.ignored_obstacle_id = None;
            obj.work.supply.truck_state = SupplyTruckState::Regrouping;
            obj.work.supply.force_pending = true;
            obj.work.supply.next_dock_action_frame = 0;
            if matches!(
                obj.ai_state(),
                AIState::ReturningResources | AIState::Gathering
            ) {
                let mut audio =
                    crate::game_logic::ObjectAudio::queue(&mut self.queued_audio_events);
                obj.stop_moving(&mut audio);
                obj.clear_target(&mut audio);
            }
        }
        self.set_ai_state_decision_aware_for_ai(object_id, AIState::Idle)?;
        let Some((dest_pos, radius)) = self.find_supply_regroup_target(team, owner_player_id, from)
        else {
            return Ok(());
        };
        let truck_r = self.objects.get(&object_id).map_or(0.0, regroup_radius);
        let center_dist =
            crate::game_logic::host_hero_abilities::horizontal_distance(dest_pos, from);
        // C++ FROM_BOUNDINGSPHERE_2D against 15. Overlapping spheres stay put.
        let gap = (center_dist - radius - truck_r).max(0.0);
        let goal = if gap * gap > REGROUP_SUCCESS_DISTANCE_SQUARED {
            use crate::game_logic::host_repair::DOZER_FIND_POSITION_OVERLAP_SPHERE;
            let grid_live = self.pathfinding_system.grid.width() > 0
                && self.pathfinding_system.grid.height() > 0;
            let is_cliff = |p: Vec3| self.terrain_is_cliff_at(p);
            let is_underwater = |p: Vec3| self.is_underwater_at(p);
            let is_impassable = |p: Vec3| {
                if !grid_live {
                    return false;
                }
                let cell = self.pathfinding_system.grid.world_to_grid(p);
                self.pathfinding_system.grid.cell_type(cell) == PathfindCellType::Impassable
            };
            let overlaps_object = |p: Vec3| {
                self.objects.registered_values().any(|o| {
                    if !o.is_alive() {
                        return false;
                    }
                    let r =
                        o.display.selection_radius.max(0.0) + DOZER_FIND_POSITION_OVERLAP_SPHERE;
                    let d = o.get_position();
                    let dx = d.x - p.x;
                    let dz = d.z - p.z;
                    dx * dx + dz * dz <= r * r
                })
            };
            let query = DozerFindPositionQuery {
                source: from,
                is_cliff: Some(&is_cliff),
                is_impassable: Some(&is_impassable),
                is_underwater: Some(&is_underwater),
                overlaps_object: Some(&overlaps_object),
                ..DozerFindPositionQuery::default()
            };
            find_position_around_dozer(dest_pos, &query)
        } else {
            None
        };
        if let Some(approach) = goal {
            self.path_approach_with_state(object_id, approach, AIState::Moving);
        }
        Ok(())
    }

    fn find_supply_regroup_target(
        &self,
        team: Team,
        owner_player_id: Option<u32>,
        from: Vec3,
    ) -> Option<(Vec3, f32)> {
        // Prefer a supply center to a command center, then any structure.
        // Strict distance comparison keeps roster order on a tie.
        #[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
        enum Priority {
            Structure,
            CommandCenter,
            SupplyCenter,
        }
        let mut best: Option<(Priority, f32, &Object)> = None;
        for obj in self.objects.registered_values() {
            if !obj.is_alive() || obj.status.destroyed || obj.team != team {
                continue;
            }
            if owner_player_id.is_some()
                && self.player_owner_for_host_object(obj) != owner_player_id
            {
                continue;
            }
            if !obj.is_constructed() || obj.status.sold {
                continue;
            }
            let priority = if obj.is_kind_of(KindOf::SupplyCenter)
                || obj.is_kind_of(KindOf::FSSupplyCenter)
                || obj.thing().template.docking.dock_kind
                    == crate::game_logic::DockKind::SupplyCenter
            {
                Priority::SupplyCenter
            } else if obj.is_kind_of(KindOf::CommandCenter) {
                Priority::CommandCenter
            } else if obj.is_kind_of(KindOf::Structure) {
                Priority::Structure
            } else {
                continue;
            };
            let offset = obj.get_position() - from;
            let distance = offset.x * offset.x + offset.z * offset.z;
            if best.is_none_or(|(rank, nearest, _)| {
                priority > rank || (priority == rank && distance < nearest)
            }) {
                best = Some((priority, distance, obj));
            }
        }
        best.map(|(_, _, obj)| (obj.get_position(), regroup_radius(obj)))
    }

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

    pub(super) fn tick_gathering_support_state(
        &mut self,
        order: SupportOrder,
        dt: f32,
        tree_move_frame: u32,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        let SupportOrder {
            object_id,
            team,
            owner_player_id,
            position,
            target_id,
            can_move,
        } = order;
        if !self.prepare_supply_trip(object_id, effects)? {
            return Ok(());
        }

        let Some(source_id) = target_id else {
            // Physical removal clears every order aimed at the warehouse.
            // Keep the collector on its route, including any partial load.
            if self.objects.get(&object_id).is_some_and(|unit| {
                unit.thing()
                    .template
                    .docking
                    .supply_truck_metadata
                    .is_some()
            }) {
                return self.route_supply_wanting(order, effects);
            }
            self.set_ai_state_decision_aware_with_effects(object_id, AIState::Idle, effects)?;
            return Ok(());
        };

        let Some(source) = self.objects.get(&source_id).filter(|s| s.is_alive()) else {
            // The dock session ended. Bank partial loads before picking a new source.
            return self.route_supply_wanting(order, effects);
        };
        let source_pos = source.get_position();
        let source_supplies = source.work.stored_resources.supplies;
        let warehouse_boxes = source.warehouse_boxes();
        let dock = &source.thing().template.docking;
        let source_is_warehouse = dock.dock_kind == crate::game_logic::DockKind::SupplyWarehouse;
        let delete_when_empty = dock.dock_delete_when_empty;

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
        if source_is_warehouse
            && !(self.try_claim_dock(source_id, object_id, effects.pristine_bones)?)
        {
            return Ok(());
        }

        if let Some(metadata) = collector_metadata {
            let delay = self.box_loading_frames(&metadata);
            let Some(collector) = self.objects.get_mut(&object_id) else {
                return Ok(());
            };
            if !collector
                .work
                .supply
                .ready_to_load(self.timing.frame, delay)
            {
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
            let carried = self
                .objects
                .get(&object_id)
                .map_or(0, |o| o.carried_supply_boxes());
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
                self.route_supply_wanting(
                    SupportOrder {
                        position: new_pos,
                        ..order
                    },
                    effects,
                )?;
                return Ok(());
            }
            let (remaining, next_carried, accepted) =
                crate::game_logic::host_supply_gather::warehouse_action_transfer_one_box(
                    warehouse_boxes,
                    carried,
                    metadata.max_boxes,
                );
            if !accepted {
                self.release_dock_if_holder(source_id, object_id);
                return self.route_supply_wanting(order, effects);
            }
            // The warehouse was already debited when gainOneBox ran.
            let warehouse_maximum = self.objects.get_mut(&source_id).map(|warehouse| {
                warehouse.set_warehouse_boxes(remaining);
                warehouse
                    .get_template()
                    .docking
                    .dock_starting_boxes
                    .unwrap_or(0)
            });
            let ready = self
                .timing
                .frame
                .saturating_add(self.box_loading_frames(&metadata));
            if let Some(collector) = self.objects.get_mut(&object_id) {
                collector.set_carried_supply_boxes(next_carried);
                collector.work.supply.next_dock_action_frame = ready;
            }
            self.update_receiving_drawable_supply_status(
                object_id,
                metadata.max_boxes,
                next_carried,
                effects,
            );
            if let Some(maximum) = warehouse_maximum
                && (remaining != 0 || !delete_when_empty)
            {
                self.update_receiving_drawable_supply_status(
                    source_id, maximum, remaining, effects,
                );
            }
            (next_carried >= metadata.max_boxes, remaining == 0)
        } else {
            if collector_metadata.is_some() {
                return self.route_supply_wanting(order, effects);
            }
            let taken = (100.0 * dt) as u32;
            let mut is_full = false;
            if let Some(collector) = self.objects.get_mut(&object_id) {
                let carried = collector
                    .work
                    .stored_resources
                    .supplies
                    .saturating_add(taken)
                    .min(1000);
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
                Self::mark_object_destroyed_authority_aware(
                    source,
                    None,
                    &mut self.feedback.health_events,
                );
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
        let session_failed_same_tick =
            source_is_warehouse && depleted && delete_when_empty && collector_metadata.is_some();
        if session_failed_same_tick {
            self.release_dock_if_holder(source_id, object_id);
        }

        if is_full && !source_is_warehouse {
            self.begin_return_to_supply_center(order, effects)?;
        } else if session_failed_same_tick {
            // The last successful action ends a DeleteWhenEmpty dock session
            // immediately. Its destruction can clear the old target before
            // another warehouse action would route the partial load home.
            self.route_supply_wanting(order, effects)?;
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
        metadata
            .warehouse_delay_frames
            .max(FRAMES_PER_BOX * boxes / (boxes + 1))
    }

    pub(super) fn tick_returning_resources_support_state(
        &mut self,
        order: SupportOrder,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        let SupportOrder {
            object_id,
            target_id,
            ..
        } = order;
        if !self.prepare_supply_trip(object_id, effects)? {
            return Ok(());
        }
        let Some(center) = self.select_supply_center_or_regroup(order)? else {
            return Ok(());
        };
        if !self.try_claim_dock(center, object_id, effects.pristine_bones)? {
            return Ok(());
        }

        let Some(carrier) = self.objects.get_mut(&object_id) else {
            self.release_dock_if_holder(center, object_id);
            return Ok(());
        };
        let metadata = carrier.thing().template.docking.supply_truck_metadata;
        let carried = if let Some(truck) = metadata {
            if !carrier
                .work
                .supply
                .ready_to_unload(self.timing.frame, truck.center_delay_frames)
            {
                return Ok(());
            }
            // SupplyCenterDockUpdate.cpp:79–81 synchronously updates the
            // drawable on each box loss, before paying the center owner.
            let price = self.supply_box_value() as u32;
            price.wrapping_mul(self.drain_receiving_supply_boxes(object_id, effects))
        } else {
            let amount = carrier.work.stored_resources.supplies;
            carrier.set_stored_supplies(0);
            amount
        };
        let delivery = self.supply_delivery(object_id, carried);
        let credit = delivery.value(metadata.is_some());
        if credit > 0 {
            self.credit_supply_center(center, order, carried, credit);
            self.grant_center_temporary_stealth(center, object_id);
        }
        // Even an empty carrier ends its exclusive docking session.
        self.release_dock_if_holder(center, object_id);
        if carried == 0 {
            return self.route_supply_wanting(order, effects);
        }
        #[cfg(test)]
        {
            let total = &mut self.observations.support.supply_lines_bonus_cash_total;
            *total = total.saturating_add(delivery.supply_lines);
        }
        if delivery.worker_shoes > 0 {
            self.special_ops
                .unit_abilities
                .gla_worker
                .record_shoes_drop_off_boost(delivery.worker_shoes);
        }
        let route = match target_id {
            Some(id)
                if metadata.is_none() && self.objects.get(&id).is_some_and(|s| s.is_alive()) =>
            {
                SupplyRoute::Resume(id)
            }
            _ => SupplyRoute::AfterDelivery,
        };
        self.route_supply_source(order, route, effects)
    }

    /// WorkerAIUpdate.cpp:1376 and ChinookAIUpdate.cpp:1644 query upgrades
    /// on the carrier's controller, even when delivering to an allied center.
    fn supply_delivery(&self, id: ObjectId, carried: u32) -> Delivery {
        use crate::game_logic::host_gla_worker::UPGRADE_GLA_WORKER_SHOES;
        use crate::game_logic::host_upgrades::UPGRADE_AMERICA_SUPPLY_LINES;
        let Some(carrier) = self.objects.get(&id).filter(|_| carried > 0) else {
            return Delivery {
                carried,
                ..Default::default()
            };
        };
        let owner = self
            .player_owner_for_host_object(carrier)
            .and_then(|pid| self.roster.players.get(&pid));
        let template = &carrier.thing().template;
        Delivery {
            carried,
            worker_shoes: template.worker_upgraded_supply_boost(
                owner.is_some_and(|p| p.has_unlocked_upgrade(UPGRADE_GLA_WORKER_SHOES)),
            ),
            supply_lines: crate::game_logic::host_supply_gather::collector_supply_lines_boost(
                is_supply_chinook(carrier),
                template
                    .docking
                    .supply_truck_metadata
                    .map_or(0, |m| m.upgraded_supply_boost),
                owner.is_some_and(|p| p.has_unlocked_upgrade(UPGRADE_AMERICA_SUPPLY_LINES)),
            ),
        }
    }

    fn credit_supply_center(
        &mut self,
        center: ObjectId,
        order: SupportOrder,
        carried: u32,
        credit: u32,
    ) {
        use crate::game_logic::host_supply_gather::{
            SUPPLY_CENTER_ADD_CASH_KEY, SUPPLY_CENTER_FLOATING_TEXT_ALPHA, format_gui_add_cash,
            hide_stealth_supply_cash,
        };
        let Some(dock) = self.objects.get(&center) else {
            return;
        };
        let Some(player_id) = self.player_owner_for_host_object(dock) else {
            return;
        };
        let hidden = hide_stealth_supply_cash(
            dock.status.stealthed,
            self.is_local_player(player_id),
            dock.status.detected,
        );
        let Some((player, events)) = self.player_and_economy_events_mut(player_id) else {
            return;
        };
        player.credit_supplies(credit, events);
        player.add_money_earned(credit);
        let (r, g, b) = player.color_rgb;
        self.record_supply_dropoff_event(crate::game_logic::SupplyDropoffEvent {
            carrier_id: order.object_id,
            player_id,
            carried_amount: carried,
        });
        if hidden || !self.get_draw_icon_ui() {
            return;
        }
        let mut position = order.position;
        position.y = self.terrain_height_at(position).unwrap_or(position.y);
        self.economy.income.oil_derricks.record_floating_text(
            crate::game_logic::host_oil_derrick::HostAutoDepositFloatingText {
                text: format_gui_add_cash(credit),
                text_key: SUPPLY_CENTER_ADD_CASH_KEY.to_owned(),
                position,
                color_rgba: (r, g, b, SUPPLY_CENTER_FLOATING_TEXT_ALPHA),
                amount: credit,
                spawn_frame: self.timing.frame,
                source_id: order.object_id,
                is_capture_bonus: false,
            },
        );
    }

    pub(super) fn tick_docked_support_state(
        &mut self,
        object_id: ObjectId,
        ai_state: AIState,
        target_id: Option<ObjectId>,
        tree_move_frame: u32,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        // Aircraft parking: C++ JetTakeoffOrLandingState reserves the
        // stall-column runway and keeps the hangar when
        // KeepsParkingSpaceWhenAirborne (JetAIUpdate.cpp:1630, 897-900).
        let Some(unit) = self.objects.get(&object_id) else {
            return Ok(());
        };
        if (unit.is_kind_of(KindOf::Aircraft) || unit.identity.object_type == ObjectType::Aircraft)
            && (unit.movement.target_position.is_some()
                || unit.targeting.target.is_some()
                || unit.targeting.target_location.is_some())
        {
            let _ = self.try_runway_takeoff_from_airfield_with_effects(object_id, effects);
            return Ok(());
        }

        // Prefer the actual carrier over the last order's target. Missing,
        // dead and stale carriers all require the same detachment.
        let carrier = unit
            .container_id()
            .or(target_id)
            .and_then(|id| self.objects.get(&id))
            .filter(|carrier| {
                carrier.is_alive() && carrier.contained_unit_ids().contains(&object_id)
            });
        let Some(carrier) = carrier else {
            self.release_enclosed_object(object_id);
            if let Some(unit) = self.objects.get_mut(&object_id) {
                unit.clear_target(&mut crate::game_logic::ObjectAudio::queue(
                    &mut self.queued_audio_events,
                ));
            }
            return Ok(());
        };

        let container_id = carrier.id;
        let enclosing = carrier.is_enclosing_garrison_container();
        // A non-enclosing Fire Base pins each rider to its own STATION.
        let station = if matches!(ai_state, AIState::Garrisoned) && !enclosing {
            carrier.work.building_data.as_ref().and_then(|building| {
                let index = building
                    .garrison_point_occupant
                    .iter()
                    .position(|id| *id == Some(object_id))?;
                building.garrison_station_points.get(index).copied()
            })
        } else {
            None
        };
        let pin_pos = station.unwrap_or_else(|| {
            carrier
                .transit
                .contained_by
                .filter(|&outer| self.redirected_containment_owner(outer) == container_id)
                .and_then(|outer| self.host_object(outer))
                .unwrap_or(carrier)
                .get_position()
        });
        Self::set_owned_containment_in_parts(
            &mut self.objects,
            &mut self.partition_manager,
            &mut self.roster.ai_groups,
            &mut self.pathfinding_system,
            object_id,
            Some(container_id),
            enclosing,
        );
        if !self.set_owned_object_position_with_effects(
            object_id,
            pin_pos,
            tree_move_frame,
            effects,
        ) {
            return Ok(());
        }
        let Some(unit) = self.objects.get_mut(&object_id) else {
            return Ok(());
        };
        unit.stop_moving(&mut crate::game_logic::ObjectAudio::queue(
            &mut self.queued_audio_events,
        ));
        unit.set_status_moving(false);
        self.admit_object_drawable_deselection(object_id);
        Ok(())
    }
}
