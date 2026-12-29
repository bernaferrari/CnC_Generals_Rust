//! C++ SupplyCenter/RepairDock/DockUpdate support behavior.
use super::super::super::*;
use crate::assets::pristine_bones::PristineBoneAssets;
use generals_sim::docking::{DockApproachArrival, DockApproachQueue, DockApproachTick};

#[derive(Clone, Copy)]
enum DockModelTransition {
    Docked,
    Exited,
    Cancelled,
}

impl GameLogic {
    /// Warehouse stock/status/relationship portion of C++
    /// ActionManager::canTransferSuppliesAt plus ResourceGatheringManager's
    /// clear-approach gate. Cancellation epochs are reconciled synchronously
    /// because this selector observes queue state. Caller-specific availability
    /// and shroud checks remain outside this candidate selector.
    pub(in super::super) fn supply_warehouse_available_for(
        &mut self,
        warehouse_id: ObjectId,
        collector_id: ObjectId,
    ) -> bool {
        let eligible = {
            let Some((warehouse, collector)) = self
                .objects
                .get(&warehouse_id)
                .zip(self.objects.get(&collector_id))
            else {
                return false;
            };
            warehouse.thing().template.docking.dock_kind == crate::game_logic::DockKind::SupplyWarehouse
                && warehouse.is_alive()
                && !warehouse.status.under_construction
                && !warehouse.status.sold
                && warehouse.warehouse_boxes() != 0
                && collector.thing().template.docking.supply_truck_metadata.is_some()
                && collector.is_alive()
                && !collector.status.under_construction
                && self.object_relationship(warehouse, collector)
                    != game_engine::common::game_common::Relationship::Enemies
        };
        if !eligible {
            return false;
        }
        // C++ ActionManager::canTransferSuppliesAt (ActionManager.cpp:247-255):
        // a warehouse whose shrouded status for the collector's controlling
        // player is OBJECTSHROUD_SHROUDED is illegal for HUMAN controllers;
        // fogged stays legal and AI controllers are exempt. Enforced through
        // ResourceGatheringManager.cpp:75-86,126-145 computeRelativeCost
        // FLT_MAX rejection.
        let shrouded_for_human_controller = {
            let Some((warehouse, collector)) = self
                .objects
                .get(&warehouse_id)
                .zip(self.objects.get(&collector_id))
            else {
                return false;
            };
            // Object::getShroudedStatus (Object.cpp:1778-1788): always-visible
            // objects and objects missing shroud records read CLEAR.
            if warehouse.get_template().vision.always_visible {
                false
            } else if let Some(player_id) = self.player_owner_for_host_object(collector) {
                if !self.player_is_human(player_id) {
                    false
                } else {
                    let shroud_manager = self.services.world_services.shroud();
                    match shroud_manager.lock() {
                        Ok(shroud) => shroud
                            .get_host_object_shroud_status(player_id, warehouse_id.0)
                            == Some(generals_sim::object::ObjectShroudStatus::Shrouded),
                        Err(_) => false,
                    }
                }
            } else {
                false
            }
        };
        if shrouded_for_human_controller {
            return false;
        }
        self.sync_host_dock_queue_cancellations_for_dock(warehouse_id);
        self.logistics.transports.host_dock_approach_queues
            .is_clear_to_approach(warehouse_id, collector_id)
    }

    /// Consume only cancellation epochs for docker IDs represented in this
    /// world's queues. Object setters record epochs synchronously; this owner
    /// reconciles queue state at mutable observers and applies dock fields at
    /// its next mutable boundary.
    pub(crate) fn sync_host_dock_queue_cancellations(&mut self) {
        if !self.logistics.transports.host_dock_approach_queues.any_cancel_epoch_changed(|docker_id| {
            self.objects
                .get(&docker_id)
                .map(|object| object.work.docking.cancel_epoch)
        }) {
            return;
        }
        let tracked = self.logistics.transports.host_dock_approach_queues.tracked_docker_ids();
        if tracked.is_empty() {
            return;
        }
        let current_epochs: Vec<_> = tracked
            .into_iter()
            .map(|docker_id| {
                (
                    docker_id,
                    self.objects
                        .get(&docker_id)
                        .map(|object| object.work.docking.cancel_epoch),
                )
            })
            .collect();
        let objects = &self.objects;
        self.logistics.transports.host_dock_approach_queues
            .reconcile_cancel_epochs(&current_epochs, |docker_id| {
                let mut docks: Vec<_> = objects
                    .registered()
                    .filter_map(|(dock_id, dock)| {
                        (dock.work.docking.active_docker == Some(docker_id)).then_some(*dock_id)
                    })
                    .collect();
                docks.sort_unstable();
                docks
            });
    }

    pub(crate) fn sync_host_dock_queue_cancellations_for_dock(&mut self, dock_id: ObjectId) {
        let active_docker = self
            .objects
            .get(&dock_id)
            .and_then(|dock| dock.work.docking.active_docker);
        let tracked = self
            .logistics.transports.host_dock_approach_queues
            .tracked_docker_ids_for_dock(dock_id, active_docker);
        if tracked.is_empty() {
            return;
        }
        let current_epochs: Vec<_> = tracked
            .into_iter()
            .map(|docker_id| {
                (
                    docker_id,
                    self.objects
                        .get(&docker_id)
                        .map(|object| object.work.docking.cancel_epoch),
                )
            })
            .collect();
        let objects = &self.objects;
        self.logistics.transports.host_dock_approach_queues
            .reconcile_dock_cancel_epochs(&current_epochs, |docker_id| {
                let mut docks: Vec<_> = objects
                    .registered()
                    .filter_map(|(dock_id, dock)| {
                        (dock.work.docking.active_docker == Some(docker_id)).then_some(*dock_id)
                    })
                    .collect();
                docks.sort_unstable();
                docks
            });
    }

    pub(crate) fn sync_host_dock_queue_cancellations_for_docker(&mut self, docker_id: ObjectId) {
        let is_tracked = self
            .logistics.transports.host_dock_approach_queues
            .tracks_docker(docker_id);
        if !is_tracked {
            return;
        }
        let current = self
            .objects
            .get(&docker_id)
            .map(|object| object.work.docking.cancel_epoch);
        let objects = &self.objects;
        self.logistics.transports.host_dock_approach_queues
            .reconcile_cancel_epochs(&[(docker_id, current)], |docker_id| {
                let mut docks: Vec<_> = objects
                    .registered()
                    .filter_map(|(dock_id, dock)| {
                        (dock.work.docking.active_docker == Some(docker_id)).then_some(*dock_id)
                    })
                    .collect();
                docks.sort_unstable();
                docks
            });
    }

    /// Operation-local active-owner projection for destruction cleanup. The
    /// queue stores no second mutable active-owner table.
    fn host_dock_active_owners(&self) -> Vec<(ObjectId, ObjectId)> {
        let mut active: Vec<_> = self
            .objects
            .registered()
            .filter_map(|(dock_id, dock)| {
                dock.work.docking.active_docker
                    .map(|docker_id| (*dock_id, docker_id))
            })
            .collect();
        active.sort_unstable_by_key(|(dock_id, docker_id)| (dock_id.0, docker_id.0));
        active
    }

    /// Apply dock field/model effects deferred by an earlier cancellation
    /// observation at a mutable GameLogic boundary.
    pub(super) fn apply_pending_host_dock_cancellation_effects(&mut self) {
        let pending = self
            .logistics.transports.host_dock_approach_queues
            .take_pending_cancel_effects();
        for (dock_id, docker_id) in pending {
            self.clear_dock_holder_without_reconcile(
                dock_id,
                docker_id,
                DockModelTransition::Cancelled,
            );
        }
    }

    fn reconcile_host_dock_cancellations_for_dock(&mut self, dock_id: ObjectId) {
        self.sync_host_dock_queue_cancellations_for_dock(dock_id);
        self.apply_pending_host_dock_cancellation_effects();
    }

    /// Seed active-session cancellation identity after queue-tail restore has
    /// assigned `Docking::active_docker` on its already-admitted objects.
    pub(crate) fn track_restored_active_docker(&mut self, docker_id: ObjectId) {
        let epoch = self
            .objects
            .get(&docker_id)
            .map(|object| object.work.docking.cancel_epoch)
            .unwrap_or(0);
        self.logistics.transports.host_dock_approach_queues
            .track_restored_active_docker(docker_id, epoch);
    }

    #[cfg(test)]
    pub(crate) fn host_dock_approach_queue_snapshot(
        &self,
    ) -> Vec<(
        ObjectId,
        DockApproachQueue,
    )> {
        self.host_dock_approach_snapshot().0
    }

    /// Read-only save projection of both queue slots and active docker fields.
    /// Cancellation reconciliation removes queue ownership immediately but
    /// leaves Object/model effects queued for the next mutable boundary. Keep
    /// those two serialized views consistent by excluding those pending active
    /// holders from this detached projection.
    pub(crate) fn host_dock_approach_snapshot(
        &self,
    ) -> (
        Vec<(
            ObjectId,
            DockApproachQueue,
        )>,
        Vec<(ObjectId, ObjectId)>,
    ) {
        // Snapshot construction is intentionally read-only. Reconcile a
        // detached queue projection so a cancellation already observable at
        // this save boundary is reflected without interior mutation or a
        // second writable owner.
        let mut queues = self.logistics.transports.host_dock_approach_queues.clone();
        let tracked = queues.tracked_docker_ids();
        let current_epochs: Vec<_> = tracked
            .into_iter()
            .map(|docker_id| {
                (
                    docker_id,
                    self.objects
                        .get(&docker_id)
                        .map(|object| object.work.docking.cancel_epoch),
                )
            })
            .collect();
        let objects = &self.objects;
        queues.reconcile_cancel_epochs(&current_epochs, |docker_id| {
            let mut docks: Vec<_> = objects
                .registered()
                .filter_map(|(dock_id, dock)| {
                    (dock.work.docking.active_docker == Some(docker_id)).then_some(*dock_id)
                })
                .collect();
            docks.sort_unstable();
            docks
        });
        let pending_effects: std::collections::HashSet<_> =
            queues.take_pending_cancel_effects().into_iter().collect();
        let mut dock_ids: Vec<_> = self.objects.registered_keys().copied().collect();
        dock_ids.sort_unstable();
        let active = dock_ids
            .into_iter()
            .filter_map(|dock_id| {
                let docker_id = self.objects.get(&dock_id)?.work.docking.active_docker?;
                (!pending_effects.contains(&(dock_id, docker_id))).then_some((dock_id, docker_id))
            })
            .collect();
        (queues.snapshot(), active)
    }

    pub(crate) fn restore_host_dock_approach_queues(
        &mut self,
        mut entries: Vec<(
            ObjectId,
            DockApproachQueue,
        )>,
    ) {
        // DockUpdate::xfer reads the packed reached booleans into a temporary
        // and does not write them back to the newly constructed vector.
        for (dock_id, queue) in &mut entries {
            if self.objects.get(dock_id).is_some_and(|dock|
                dock.thing().template.docking.dock_kind == crate::game_logic::DockKind::RailedTransport
            ) {
                queue.reached.fill(false);
            }
        }
        let owner_ids: std::collections::HashSet<_> = entries
            .iter()
            .flat_map(|(_, queue)| queue.owned_dockers())
            .collect();
        let object_epochs: HashMap<_, _> = owner_ids
            .into_iter()
            .filter_map(|docker_id| {
                self.objects
                    .get(&docker_id)
                    .map(|object| (docker_id, object.work.docking.cancel_epoch))
            })
            .collect();
        self.logistics.transports.host_dock_approach_queues
            .restore(entries, &object_epochs);
    }

    pub(crate) fn reset_host_dock_approach_queues(&mut self) {
        self.logistics.transports.host_dock_approach_queues.clear();
    }

    pub(crate) fn remove_host_dock_approach_queue(
        &mut self,
        dock_id: ObjectId,
        removed_active_docker: Option<ObjectId>,
    ) {
        let active_elsewhere: Vec<_> = self
            .host_dock_active_owners()
            .into_iter()
            .filter_map(|(active_dock, docker)| (active_dock != dock_id).then_some(docker))
            .collect();
        self.logistics.transports.host_dock_approach_queues.remove_dock(
            dock_id,
            removed_active_docker,
            &active_elsewhere,
        );
    }

    /// How far from the middle of a repair yard its crew still gets to a
    /// vehicle. The yard is solid, so nobody drives into its middle.
    pub(super) fn repair_reach(&self, yard: ObjectId, vehicle: ObjectId) -> f32 {
        let near = crate::game_logic::host_repair::HOST_REPAIR_INTERACT_RANGE;
        if !self.rules.motion_rules.enhanced() { return near; }
        let wide = |id| self.objects.get(&id).map_or(0., |o| o.geometry_info().bounding_circle_radius());
        (wide(yard) + wide(vehicle) + crate::game_logic::PATHFIND_CELL_SIZE_F_RESIDUAL).max(near)
    }

    /// DockUpdate::onEnterReached releases the slot after the docker reaches
    /// DockStart, while the dock retains its active docker.
    pub(crate) fn host_dock_enter_reached(&mut self, dock_id: ObjectId, docker_id: ObjectId) {
        self.logistics.transports.host_dock_approach_queues.on_enter_reached(dock_id, docker_id);
    }

    pub(crate) fn try_claim_dock(
        &mut self,
        dock_id: ObjectId,
        docker_id: ObjectId,
        assets: Option<&dyn PristineBoneAssets>,
    ) -> generals_sim::GameLogicResult<bool> {
        self.try_claim_dock_with_waiting_source(dock_id, docker_id, assets, None)
    }

    pub(crate) fn try_claim_railed_dock(
        &mut self, dock_id: ObjectId, docker_id: ObjectId,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<bool> {
        let waiting = self.railed_dock_waiting_world(dock_id, effects)
            .map_err(generals_sim::GameLogicError::Configuration)?;
        self.try_claim_dock_with_waiting_source(dock_id, docker_id, None, Some(waiting))
    }

    fn try_claim_dock_with_waiting_source(
        &mut self,
        dock_id: ObjectId,
        docker_id: ObjectId,
        assets: Option<&dyn PristineBoneAssets>,
        rail_waiting: Option<Vec<Vec3>>,
    ) -> generals_sim::GameLogicResult<bool> {
        self.reconcile_host_dock_cancellations_for_dock(dock_id);
        if rail_waiting.is_some() {
            let pending = self.objects.get(&dock_id)
                .and_then(|dock| dock.transit.railed_dock.queue_moves.get(&docker_id).copied());
            if let Some(pending) = pending {
                if !self.railed_birth_alive(pending.docker)
                    || !self.logistics.transports.host_dock_approach_queues.owns_approach(dock_id, docker_id) {
                    if let Some(dock) = self.objects.get_mut(&dock_id) {
                        dock.transit.railed_dock.queue_moves.remove(&docker_id);
                    }
                } else {
                    let rider = &self.objects[&docker_id];
                    if rider.get_position() != pending.goal
                        && !(pending.started && Self::host_internal_move_reached_goal(rider))
                    {
                        if !pending.started {
                            let state = rider.ai_state();
                            let started =
                                self.dock_approach_with_state(docker_id, pending.goal, state);
                            if let Some(stage) = self.objects.get_mut(&dock_id).and_then(|dock| {
                                dock.transit.railed_dock.queue_moves.get_mut(&docker_id)
                            }) {
                                stage.started = started;
                            }
                        }
                        return Ok(false);
                    }
                    self.logistics.transports.host_dock_approach_queues.on_approach_reached(dock_id, docker_id);
                    if let Some(dock) = self.objects.get_mut(&dock_id) {
                        dock.transit.railed_dock.queue_moves.remove(&docker_id);
                    }
                }
            }
        }
        let (
            current,
            template_name,
            is_repair,
            dock_kind,
            delete_when_empty,
            dock_pos,
            dock_major,
            ignore_bones,
            dock_crippled,
            authored_approach_positions,
        ) = match self.objects.get(&dock_id) {
            Some(dock) => {
                let warehouse = dock.thing().template.docking.dock_kind
                    == crate::game_logic::DockKind::SupplyWarehouse
                    || dock.thing().template.docking.dock_delete_when_empty
                    || dock
                        .identity.template_name
                        .as_bytes()
                        .windows(10)
                        .any(|w| w.eq_ignore_ascii_case(b"supplypile"));
                let body = dock.active_body_ledger.body_damage_state;
                let crippled = warehouse
                    && matches!(
                        body,
                        generals_sim::object::BodyDamageType::ReallyDamaged
                            | generals_sim::object::BodyDamageType::Rubble
                    );
                (
                    dock.work.docking.active_docker,
                    dock.identity.template_name.clone(),
                    dock.is_kind_of(crate::game_logic::KindOf::RepairPad),
                    dock.thing().template.docking.dock_kind,
                    dock.thing().template.docking.dock_delete_when_empty,
                    dock.get_position(),
                    if dock.geometry_info().authored {
                        (*dock.geometry_info()).bounding_circle_radius()
                    } else {
                        dock.display.selection_radius
                    },
                    dock.is_kind_of(KindOf::IgnoreDockingBones),
                    crippled,
                    dock.thing().template.docking.dock_number_approach_positions,
                )
            }
            None => return Ok(false),
        };
        let current_alive = current
            .and_then(|id| self.objects.get(&id))
            .is_some_and(|object| {
                object.is_alive()
                    && crate::game_logic::host_supply_gather::is_live_dock_ai_state(
                        &object.ai_state(),
                    )
            });
        let docker = self.objects.get(&docker_id);
        let docker_alive = docker.is_some_and(|object| object.is_alive());
        let docker_pos = docker.map_or(dock_pos, |object| object.get_position());
        let arrival = match dock_kind {
            DockKind::RailedTransport => DockApproachArrival::Railed,
            // Hulls and helicopters are solid: the exact spot may be taken.
            _ if is_repair && self.rules.motion_rules.enhanced() => {
                DockApproachArrival::Alongside(self.repair_reach(dock_id, docker_id))
            }
            DockKind::SupplyWarehouse | DockKind::SupplyCenter if self.rules.motion_rules.enhanced() => {
                let flies = docker.is_some_and(|object| object.motion.locomotor.locomotor_surfaces & crate::game_logic::object::LOCO_SURFACE_AIR != 0);
                let hull = docker.map_or(0., |object| object.geometry_info().bounding_circle_radius());
                if flies {
                    DockApproachArrival::Overhead(dock_major * 0.8)
                } else {
                    DockApproachArrival::Alongside(dock_major + hull + crate::game_logic::PATHFIND_CELL_SIZE_F_RESIDUAL)
                }
            }
            DockKind::SupplyWarehouse | DockKind::SupplyCenter
                if docker.is_some_and(|object| {
                    object.motion.locomotor.locomotor_surfaces & crate::game_logic::object::LOCO_SURFACE_AIR != 0
                        && !object.host_uses_close_enough_dist_3d()
                }) =>
            {
                DockApproachArrival::AtCruiseHeight
            }
            _ => DockApproachArrival::AtPosition,
        };
        let n = if dock_kind == crate::game_logic::DockKind::RailedTransport {
            self.railed_dock_definition(dock_id).map(|definition| (definition.approach_positions, definition.allows_passthrough))
                .ok_or_else(|| generals_sim::GameLogicError::Configuration(
                    "railed dock requires receiving RailedTransportDockUpdate module data".into()
                ))?.0
        } else {
            authored_approach_positions.unwrap_or_else(|| {
                crate::game_logic::host_supply_gather::number_approach_positions_for_dock(
                    &template_name, dock_kind, is_repair, delete_when_empty,
                )
            })
        };
        let is_railed = rail_waiting.is_some();
        let waiting_bones = if let Some(waiting) = rail_waiting {
            Some(waiting)
        } else if ignore_bones || n <= 0 {
            Some(Vec::new())
        } else {
            self.optional_pristine_world_bone_positions(
                &self.objects[&dock_id],
                assets,
                "DockWaiting",
                1,
                n as usize,
                (0, 0),
            )
        };
        let docker_cancel_epoch = self
            .objects
            .get(&docker_id)
            .map(|object| object.work.docking.cancel_epoch)
            .unwrap_or(0);
        let objects = &self.objects;
        let tick = {
            self.logistics.transports.host_dock_approach_queues.tick(
                dock_id,
                docker_id,
                docker_cancel_epoch,
                n,
                docker_alive,
                current,
                current_alive,
                docker_pos,
                dock_pos,
                dock_major,
                waiting_bones.as_deref(),
                self.timing.frame,
                dock_crippled,
                arrival,
                |id| {
                    objects.get(&id).is_some_and(|object| {
                        object.is_alive()
                            && (id == docker_id
                                || crate::game_logic::host_supply_gather::is_live_dock_ai_state(
                                    &object.ai_state(),
                                ))
                    })
                },
                |docker_id| {
                    objects
                        .registered()
                        .any(|(_, dock)| dock.work.docking.active_docker == Some(docker_id))
                },
            )
        };
        match tick {
            DockApproachTick::ClearToAct => {
                if let Some(dock) = self.objects.get_mut(&dock_id) {
                    dock.work.docking.active_docker = Some(docker_id);
                }
                if current != Some(docker_id) && arrival != DockApproachArrival::Railed {
                    self.apply_docking_model_conditions(dock_id, docker_id, DockModelTransition::Docked);
                }
                self.clear_worker_moving_while_docking(dock_id, docker_id);
                Ok(true)
            }
            DockApproachTick::PathTo(goal) => {
                let goal = if is_railed {
                    self.find_owned_dock_approach_position(dock_id, docker_id, goal)?
                } else {
                    goal
                };
                let state = self
                    .objects
                    .get(&docker_id)
                    .map(|o| o.ai_state())
                    .unwrap_or(AIState::Idle);
                let started = self.dock_approach_with_state(docker_id, goal, state);
                if is_railed
                    && let Some(docker) = self.railed_birth(docker_id)
                    && let Some(dock) = self.objects.get_mut(&dock_id)
                {
                    dock.transit.railed_dock.queue_moves.insert(
                        docker_id,
                        generals_sim::railed_transport::RailedQueueMove {
                            docker,
                            goal,
                            started,
                        },
                    );
                }
                Ok(false)
            }
            DockApproachTick::TimedOut => {
                self.release_dock_if_holder(dock_id, docker_id);
                self.on_dock_wait_timeout(dock_id, docker_id)?;
                Ok(false)
            }
            DockApproachTick::Blocked => Ok(false),
        }
    }

    #[cfg(test)]
    pub(crate) fn try_claim_dock_for_test(
        &mut self,
        dock_id: ObjectId,
        docker_id: ObjectId,
    ) -> generals_sim::GameLogicResult<bool> {
        self.try_claim_dock(dock_id, docker_id, None)
    }

    #[cfg(test)]
    pub(crate) fn supply_center_accepts_deposit_for_test(
        &self,
        center_id: ObjectId,
        team: Team,
        owner_player_id: Option<u32>,
    ) -> bool {
        self.supply_center_accepts_deposit(center_id, team, owner_player_id)
    }

    #[cfg(test)]
    pub(crate) fn update_support_states_for_test(&mut self, ids: &[ObjectId], dt: f32) {
        let _ = self.update_support_states(ids, dt);
    }

    #[cfg(test)]
    pub(crate) fn scan_guard_inner_target_for_test(
        &self,
        object_id: ObjectId,
        _team: Team,
        scan_anchor: glam::Vec3,
        acquire_radius: f32,
        flying_only: bool,
        enter_guard: bool,
        hijack_guard: bool,
        polygon: Option<&game_engine::polygon_trigger::PolygonTrigger>,
    ) -> Option<ObjectId> {
        self.scan_guard_inner_target(
            object_id,
            scan_anchor,
            acquire_radius,
            flying_only,
            enter_guard,
            hijack_guard,
            polygon,
        )
    }

    pub(super) fn release_dock_if_holder(&mut self, dock_id: ObjectId, docker_id: ObjectId) {
        self.reconcile_host_dock_cancellations_for_dock(dock_id);
        self.clear_dock_holder_without_reconcile(dock_id, docker_id, DockModelTransition::Exited);
    }

    fn clear_dock_holder_without_reconcile(
        &mut self,
        dock_id: ObjectId,
        docker_id: ObjectId,
        transition: DockModelTransition,
    ) {
        let was_holder = self.objects.get_mut(&dock_id).is_some_and(|dock| {
            dock.transit.railed_dock.cancel_approach(docker_id);
            dock.work.docking.release(docker_id)
        });
        let active_elsewhere = self.objects.registered().any(|(other_id, dock)| {
            *other_id != dock_id && dock.work.docking.active_docker == Some(docker_id)
        });
        self.logistics.transports.host_dock_approach_queues.cancel_dock(
            dock_id,
            docker_id,
            active_elsewhere,
        );
        if was_holder {
            self.apply_docking_model_conditions(dock_id, docker_id, transition);
        }
    }

    /// C++ `AIDockState::onExit` → `AIDockMachine::halt` → `DockUpdate::cancelDock`.
    pub(crate) fn cancel_dock_reservation(&mut self, docker_id: ObjectId) {
        self.sync_host_dock_queue_cancellations_for_docker(docker_id);
        self.apply_pending_host_dock_cancellation_effects();
        let mut docks = Vec::new();
        if let Some(obj) = self.objects.get(&docker_id) {
            if let Some(id) = obj.work.supply.preferred_dock_id {
                docks.push(id);
            }
            if let Some(id) = obj.targeting.target
                && !docks.contains(&id)
            {
                docks.push(id);
            }
        }
        for (id, obj) in self.objects.registered() {
            if (obj.work.docking.active_docker == Some(docker_id)
                || obj.work.docking.repair.last_repair == Some(docker_id)
                || obj.transit.railed_dock.queue_moves.contains_key(&docker_id))
                && !docks.contains(id)
            {
                docks.push(*id);
            }
        }
        for dock_id in docks {
            self.clear_dock_holder_without_reconcile(
                dock_id,
                docker_id,
                DockModelTransition::Cancelled,
            );
        }
        self.logistics.transports.host_dock_approach_queues
            .cancel_docker(docker_id);
    }

    /// Object::~Object deletes AI modules after native destruction/team unlink.
    /// The docker has left lookup, so use its still-owned preferred/target facts
    /// in addition to tracked approach slots and surviving dock holders.
    pub(in crate::game_logic) fn cancel_retiring_dock_reservation(&mut self, object: &Object) {
        self.cancel_dock_reservation(object.id);
        let mut docks = Vec::new();
        if let Some(dock) = object.work.supply.preferred_dock_id {
            docks.push(dock);
        }
        if let Some(dock) = object.targeting.target
            && !docks.contains(&dock)
        {
            docks.push(dock);
        }
        for dock in docks {
            self.clear_dock_holder_without_reconcile(
                dock,
                object.id,
                DockModelTransition::Cancelled,
            );
        }
    }

    /// C++ `RepairDockUpdate::isRallyPointAfterDockType` + `AIDockMoveToRallyState`.
    pub(super) fn send_to_rally_after_repair_dock(
        &mut self,
        docker_id: ObjectId,
        dock_id: ObjectId,
    ) -> generals_sim::GameLogicResult<()> {
        let Some(dock) = self.objects.get(&dock_id) else {
            return Ok(());
        };
        if !dock.is_kind_of(KindOf::RepairPad) {
            return Ok(());
        }
        let passthrough =
            crate::game_logic::host_dock_contain_exit_heal::dock_allows_passthrough(
                &dock.identity.template_name,
            );
        let Some(rally) = dock.work.building_data.as_ref().and_then(|b| b.rally_point) else {
            return Ok(());
        };
        if passthrough {
            // C++ AIDockMoveToExitState::onEnter (AIDock.cpp:700-703) clears
            // adjust in the same branch as ignoreObstacle. This rally skips
            // that state, so both writes happen before the queued path.
            if let Some(docker) = self.objects.get_mut(&docker_id) {
                docker.set_adjust_destinations(false);
            }
            self.path_approach_with_state_ignoring(
                docker_id,
                rally,
                AIState::Moving,
                Some(dock_id),
            );
            if let Some(obj) = self.objects.get_mut(&docker_id) {
                obj.motion.blocking.ignored_obstacle_id = Some(dock_id);
            }
        } else {
            self.path_approach_with_state(docker_id, rally, AIState::Moving);
        }
        if self
            .objects
            .get(&docker_id)
            .is_some_and(|unit| !unit.movement.path.is_empty())
        {
            self.set_ai_state_decision_aware_for_ai(docker_id, AIState::Moving)?;
            if let Some(unit) = self.objects.get_mut(&docker_id) {
                unit.set_status_moving(true);
                unit.motion.navigation.is_attack_path = false;
            }
        }
        Ok(())
    }

    /// C++ DockUpdate model flags for arrival, normal exit, and cancelDock.
    fn apply_docking_model_conditions(
        &mut self,
        dock_id: ObjectId,
        docker_id: ObjectId,
        transition: DockModelTransition,
    ) {
        use crate::game_logic::host_enum_table_residual::{
            docking_active_model_bit, docking_beginning_model_bit, docking_ending_model_bit,
            model_condition_bit_name_index,
        };
        let ending = 1u128 << docking_ending_model_bit();
        let docking = (1u128 << docking_beginning_model_bit())
            | (1u128 << docking_active_model_bit())
            | (1u128 << model_condition_bit_name_index("DOCKING").unwrap_or(0));
        let (clear, set) = match transition {
            DockModelTransition::Docked => (ending, docking),
            DockModelTransition::Exited => (docking, ending),
            DockModelTransition::Cancelled => (docking | ending, 0),
        };
        for id in [dock_id, docker_id] {
            if let Some(obj) = self.objects.get_mut(&id) {
                obj.model_condition_bits = (obj.model_condition_bits & !clear) | set;
            }
        }
        if matches!(transition, DockModelTransition::Docked) {
            self.clear_worker_moving_while_docking(dock_id, docker_id);
        }
    }

    /// C++ `DockUpdate::update` Worker MOVING clear at a supply-source dock.
    fn clear_worker_moving_while_docking(&mut self, dock_id: ObjectId, docker_id: ObjectId) {
        use crate::game_logic::host_enum_table_residual::{
            docking_beginning_model_bit, moving_model_bit,
        };
        let dock_is_supply = self
            .objects
            .get(&dock_id)
            .is_some_and(|dock| dock.is_kind_of(KindOf::SupplySource));
        if !dock_is_supply {
            return;
        }
        let beginning = docking_beginning_model_bit();
        let moving = moving_model_bit();
        let Some(obj) = self.objects.get_mut(&docker_id) else {
            return;
        };
        if obj.is_kind_of(KindOf::Dozer)
            && obj.is_kind_of(KindOf::Harvester)
            && (obj.model_condition_bits & (1u128 << beginning)) != 0
        {
            obj.model_condition_bits &= !(1u128 << moving);
        }
    }

    fn on_dock_wait_timeout(
        &mut self,
        dock_id: ObjectId,
        docker_id: ObjectId,
    ) -> generals_sim::GameLogicResult<()> {
        let Some((state, team, owner, pos)) = self
            .objects
            .get(&docker_id)
            .map(|o| (o.ai_state(), o.team, o.owner_player_id, o.get_position()))
        else {
            return Ok(());
        };
        match state {
            AIState::Gathering => {
                let scan = self.collector_warehouse_scan(docker_id, owner);
                if let Some(next) =
                    self.find_nearest_harvestable_supply_within(team, pos, scan, docker_id)
                    && next != dock_id
                    && let Some(dest) = self.objects.get(&next).map(|s| s.get_position())
                {
                    if let Some(obj) = self.objects.get_mut(&docker_id) {
                        obj.set_target_with_operation(
                            Some(next),
                            &mut self.events.attack_events,
                            &mut crate::game_logic::ObjectAudio::queue(
                                &mut self.queued_audio_events,
                            ),
                            self.timing.frame,
                            &mut crate::game_logic::ScriptPresentationEffects::default()
                                .reborrow_for_world(
                                    &mut self.partition_manager,
                                    &self.host_trigger_world,
                                    &self.team_factory,
                                ),
                        );
                    }
                    self.path_approach_with_state(docker_id, dest, AIState::Gathering);
                    return Ok(());
                }
                self.begin_supply_regroup(docker_id, team, owner, pos)?;
            }
            AIState::ReturningResources => {
                if let Some(obj) = self.objects.get_mut(&docker_id) {
                    obj.work.supply.truck_state = SupplyTruckState::Wanting;
                }
                self.begin_supply_regroup(docker_id, team, owner, pos)?;
            }
            _ => {}
        }
        Ok(())
    }

    pub(crate) fn try_aircraft_land_for_repair_with_effects(
        &mut self,
        unit_id: ObjectId,
        airfield_id: ObjectId,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) {
        if self.try_jet_enter_or_repair_airfield_with_effects(unit_id, airfield_id, effects) {
            return;
        }
        let Some(pos) = self.objects.get(&airfield_id).map(|a| a.get_position()) else {
            return;
        };
        let helipad = self
            .objects
            .get(&unit_id)
            .is_some_and(Self::object_is_produced_at_helipad);
        if let Some(unit) = self.objects.get_mut(&unit_id) {
            if let Some(ai) = unit.aircraft.chinook_ai.as_mut() {
                ai.command_repair([pos.x, pos.z, pos.y], airfield_id.0);
                return;
            }
            if helipad {
                unit.aircraft.flights.return_to_base_requested = true;
                if unit.work.producer_id.is_none() {
                    unit.work.producer_id = Some(airfield_id);
                }
            }
        }
        if helipad {
            let _ = self.try_return_to_base_rearm_with_effects(unit_id, effects);
        }
    }
    #[cfg(test)]
    /// C++ `RepairDockUpdate::action` drone snap-to-max via `findMyDrone`.
    pub(super) fn heal_slave_drone_with_repair_dock(
        &mut self,
        dock_id: ObjectId,
        master_id: ObjectId,
    ) {
        self.heal_slave_drone_with_repair_dock_with_effects(
            dock_id,
            master_id,
            &mut crate::game_logic::ScriptPresentationEffects::default(),
        )
    }

    #[cfg(test)]
    pub(super) fn heal_slave_drone_with_repair_dock_with_effects(
        &mut self,
        dock_id: ObjectId,
        master_id: ObjectId,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) {
        let Some(drone_id) = self.find_repair_dock_drone(master_id) else {
            return;
        };
        self.heal_repair_dock_drone_with_effects(dock_id, drone_id, presentation_effects);
    }

    // Ordered player-team traversal requires canonical admission/capture closure.
    // Keep this known lookup gap separate from receiving Body ownership.
    fn find_repair_dock_drone(&self, master_id: ObjectId) -> Option<ObjectId> {
        self.objects.registered().find_map(|(id, object)| {
            (object.is_kind_of(KindOf::Drone) && object.work.producer_id == Some(master_id))
                .then_some(*id)
        })
    }

    fn heal_repair_dock_drone_with_effects(
        &mut self,
        dock_id: ObjectId,
        drone_id: ObjectId,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) {
        if let Some(maximum) = self
            .objects
            .get(&drone_id)
            .map(|drone| drone.active_body_ledger.health.maximum)
        {
            // RepairDockUpdate::action reuses the dock-sourced DamageInfo for
            // the drone after the master's receiving Body has completed.
            let _ = self.apply_owned_healing_with_effects(
                drone_id,
                maximum,
                Some(dock_id),
                presentation_effects,
            );
        }
    }

    #[cfg(test)]
    /// RepairDockUpdate::action: cache before the exact full-health gate,
    /// receiving master then drone, and completion on the following action.
    pub(in crate::game_logic) fn repair_dock_action_owned(
        &mut self,
        dock_id: ObjectId,
        docker_id: ObjectId,
    ) -> bool {
        self.repair_dock_action_owned_with_effects(
            dock_id,
            docker_id,
            &mut crate::game_logic::ScriptPresentationEffects::default(),
        )
    }

    pub(in crate::game_logic) fn repair_dock_action_owned_with_effects(
        &mut self,
        dock_id: ObjectId,
        docker_id: ObjectId,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> bool {
        if !self.objects.get(&dock_id).is_some_and(|dock| {
            dock.thing()
                .template
                .docking.repair_dock_frames_for_full_heal
                .is_some()
        }) {
            return false;
        }
        let Some((current, maximum)) = self
            .objects
            .get(&docker_id)
            .map(|object| (object.active_body_ledger.health.current, object.active_body_ledger.health.maximum))
        else {
            return false;
        };
        // AIDockProcessDockState resolves its drone before calling action.
        let drone_id = self.find_repair_dock_drone(docker_id);
        let amount =
            self.repair_dock_heal_per_frame_for_docker(dock_id, docker_id, maximum, current);
        if current >= maximum {
            if let Some(dock) = self.objects.get_mut(&dock_id) {
                dock.work.docking.repair.last_repair = None;
            }
            return false;
        }
        let _ = self.apply_owned_healing_with_effects(
            docker_id,
            amount,
            Some(dock_id),
            presentation_effects,
        );
        if let Some(drone_id) = drone_id {
            self.heal_repair_dock_drone_with_effects(dock_id, drone_id, presentation_effects);
        }
        true
    }

    pub(super) fn repair_dock_heal_per_frame_for_docker(
        &mut self,
        pad_id: ObjectId,
        docker_id: ObjectId,
        max_hp: f32,
        current_hp: f32,
    ) -> f32 {
        let Some(pad) = self.objects.get_mut(&pad_id) else {
            return 0.0;
        };
        let frames = pad.thing().template.docking.repair_dock_frames_for_full_heal;
        pad.work.docking.repair
            .rate_for(docker_id, max_hp, current_hp, || frames)
    }

    pub(super) fn grant_center_temporary_stealth(
        &mut self,
        center_id: ObjectId,
        docker_id: ObjectId,
    ) {
        let Some(center) = self.objects.get(&center_id) else {
            return;
        };
        let grant_frames = center.thing().template.docking.dock_temporary_stealth_frames;
        self.apply_temporary_stealth_grant(center_id, docker_id, grant_frames);
    }

    /// C++ `SupplyCenterProductionExitUpdate::exitObjectViaDoor` after Wanting:
    /// grant when the producer is STEALTHED and (`isTemporaryGrant` or the
    /// new unit lacks `CAN_STEALTH`) so GPS / innate stealth wins.
    pub(crate) fn grant_supply_center_exit_temporary_stealth(
        &mut self,
        producer_id: ObjectId,
        new_id: ObjectId,
    ) {
        let Some(producer) = self.objects.get(&producer_id) else {
            return;
        };
        let Some(exit) = producer.thing().template.construction.production_exit_metadata else {
            return;
        };
        if !exit.is_supply_center() {
            return;
        }
        self.apply_temporary_stealth_grant(
            producer_id,
            new_id,
            exit.grant_temporary_stealth_frames,
        );
    }

    fn apply_temporary_stealth_grant(
        &mut self,
        center_id: ObjectId,
        unit_id: ObjectId,
        grant_frames: u32,
    ) {
        let Some(center) = self.objects.get(&center_id) else {
            return;
        };
        let center_stealthed = center.status.stealthed;
        let Some(unit) = self.objects.get(&unit_id) else {
            return;
        };
        let unit_is_temp = unit.sensors.stealth_update.frames_granted > 0;
        let unit_can_stealth = unit.sensors.concealment.innate_stealth;
        if !crate::game_logic::host_supply_gather::should_grant_temporary_stealth(
            center_stealthed,
            grant_frames,
            unit_is_temp,
            unit_can_stealth,
        ) {
            return;
        }
        if unit.stealth_can_disguise() || unit.status.destroyed {
            return;
        }
        self.receive_stealth_grant(unit_id, true, grant_frames);
    }

    /// C++ `ResourceGatheringManager::findBestSupplyCenter`: preferred dock
    /// first, then lowest distance² cost. `computeRelativeCost` applies the
    /// same transfer legality plus `DockUpdate::isClearToApproach` rejection
    /// used by warehouse selection; centers merely have no scan-distance cap.
    pub(super) fn preferred_or_allied_supply_center(
        &mut self,
        collector_id: ObjectId,
        team: Team,
        owner_player_id: Option<u32>,
        from_position: glam::Vec3,
    ) -> Option<ObjectId> {
        let preferred = self
            .objects
            .get(&collector_id)
            .and_then(|collector| collector.work.supply.preferred_dock_id);
        if let Some(center_id) = preferred
            && self.supply_center_accepts_deposit(center_id, team, owner_player_id)
            && self.supply_center_clear_to_approach(center_id, collector_id)
        {
            return Some(center_id);
        }
        // Snapshot candidates before clearance reconciliation: observing a
        // dock queue can consume cancellation epochs and needs `&mut self`.
        let candidates: Vec<_> = self
            .objects
            .registered()
            .filter_map(|(&id, obj)| {
                self.supply_center_accepts_deposit(id, team, owner_player_id)
                    .then_some((id, obj.get_position()))
            })
            .collect();
        let mut best: Option<(f32, ObjectId)> = None;
        for (id, position) in candidates {
            if !self.supply_center_clear_to_approach(id, collector_id) {
                continue;
            }
            let cost = from_position.distance_squared(position);
            if best.is_none_or(|(best_cost, _)| cost < best_cost) {
                best = Some((cost, id));
            }
        }
        best.map(|(_, id)| id)
    }

    /// Cancellation-aware `DockUpdate::isClearToApproach` gate from C++
    /// `computeRelativeCost`.
    pub(in super::super) fn supply_center_clear_to_approach(
        &mut self,
        center_id: ObjectId,
        collector_id: ObjectId,
    ) -> bool {
        self.sync_host_dock_queue_cancellations_for_dock(center_id);
        self.logistics.transports.host_dock_approach_queues
            .is_clear_to_approach(center_id, collector_id)
    }

    pub(in super::super) fn supply_center_accepts_deposit(
        &self,
        center_id: ObjectId,
        team: Team,
        owner_player_id: Option<u32>,
    ) -> bool {
        let Some(center) = self.objects.get(&center_id) else {
            return false;
        };
        // C++ canTransferSuppliesAt refuses under-construction and being-sold
        // destinations (ActionManager.cpp:199-206).
        if !center.is_alive() || !center.is_constructed() || center.status.sold {
            return false;
        }
        let is_center = center.thing().template.docking.dock_kind
            == crate::game_logic::DockKind::SupplyCenter
            || center.is_kind_of(KindOf::SupplyCenter)
            || center.thing().template.modules.has_supply_center_create;
        if !is_center {
            return false;
        }
        let center_owner = self.player_owner_for_host_object(center);
        if center_owner.is_some() && center_owner == owner_player_id {
            return true;
        }
        let _ = team;
        false
    }
}
