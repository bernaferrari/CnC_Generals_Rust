//! C++ HealContain and TunnelContain update behavior.
use super::super::super::*;

impl GameLogic {
    #[cfg(test)]
    pub(super) fn tick_heal_contain_and_tunnel(&mut self) -> generals_sim::GameLogicResult<()> {
        self.tick_heal_contain_and_tunnel_with_effects(&mut Default::default())
    }

    pub(super) fn tick_heal_contain_and_tunnel_with_effects(
        &mut self,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        use crate::game_logic::host_tunnel_network::{
            TUNNEL_FULL_HEAL_FRAMES, heal_contain_done, tunnel_tracker_heal_amount,
        };

        // C++ GarrisonContain::update: drop effectively-dead occupants so
        // FIREPOINT/STATION slots free before survivors pick a window.
        let dirty_garrisons =
            crate::game_logic::buildings::BuildingBehavior::sweep_dead_garrison_occupants_with_partition_owner(
                &mut self.objects,
                self.timing.frame,
                &mut self.events.ownership_events, &mut self.partition_manager);
        for cid in dirty_garrisons {
            self.recalc_garrison_apparent_controller_with_effects(cid, effects)?;
        }

        let mut heal_jobs: Vec<(ObjectId, u32, Vec<ObjectId>)> = Vec::new();
        for (&id, obj) in self.objects.registered() {
            if !obj.thing().template.transport.contain_module.kind.is_heal_contain() {
                continue;
            }
            if !obj.is_alive() || obj.status.under_construction {
                continue;
            }
            let frames = obj
                .thing()
                .template
                .transport.contain_module
                .frames_for_full_heal
                .unwrap_or(0);
            let occupants = obj.contained_units();
            if occupants.is_empty() {
                continue;
            }
            heal_jobs.push((id, frames, occupants));
        }
        for (container_id, frames, occupants) in heal_jobs {
            for unit_id in occupants {
                let enter_frame = self
                    .economy.infrastructure.tunnel_network
                    .contained_by_frame(unit_id)
                    .unwrap_or(self.timing.frame);
                let contained_frames = self.timing.frame.wrapping_sub(enter_frame);
                let done = heal_contain_done(contained_frames, frames);
                if let Some(amount) = self.objects.get(&unit_id).map(|unit| {
                    tunnel_tracker_heal_amount(unit.active_body_ledger.health.maximum, contained_frames, frames)
                }) {
                    // CPP HealContain::doHeal uses the container source and
                    // finishes Body callbacks before exit/next-passenger work.
                    self.apply_owned_healing_with_effects(
                        unit_id,
                        amount,
                        Some(container_id),
                        effects,
                    )?;
                    if amount > 0.0 {
                        self.economy.infrastructure.tunnel_network.record_heal_tick();
                        self.record_heal_pad_heal();
                    }
                }
                if !done {
                    continue;
                }
                // OpenContain::reserveDoorForExit returns DOOR_1 for
                // HealContain, even while its door countdown is active. The
                // receiving exit operation removes the passenger exactly once.
                self.walk_unit_via_open_contain_exit_with_effects(unit_id, container_id, effects);
                self.economy.infrastructure.tunnel_network.clear_contained_by_frame(unit_id);
                self.economy.infrastructure.tunnel_network.record_heal_auto_exit();
            }
        }

        // Each living TunnelContain::update heals the shared tracker (C++ per-entrance).
        // C++ TunnelContain.cpp:441-459 has no under_construction gate: every living
        // tunnel entrance calls tunnelSystem->healObjects(m_framesForFullHeal).
        let mut tunnel_ticks: Vec<(u32, u32)> = Vec::new();
        for obj in self.objects.registered_values() {
            if !obj.is_alive() {
                continue;
            }
            let is_tunnel = obj.is_tunnel_network_style_container()
                || obj.thing().template.transport.contain_module.kind.is_tunnel_contain();
            if !is_tunnel {
                continue;
            }
            let frames = obj
                .thing()
                .template
                .transport.contain_module
                .frames_for_full_heal
                .unwrap_or(TUNNEL_FULL_HEAL_FRAMES);
            tunnel_ticks.push((obj.tunnel_system_key(), frames));
        }
        for (player_id, frames) in tunnel_ticks {
            let passengers = self.economy.infrastructure.tunnel_network.contained_for_player(player_id);
            for unit_id in passengers {
                let enter_frame = self
                    .economy.infrastructure.tunnel_network
                    .contained_by_frame(unit_id)
                    .unwrap_or(self.timing.frame);
                let contained_frames = self.timing.frame.wrapping_sub(enter_frame);
                if let Some(amount) = self.objects.get(&unit_id).map(|unit| {
                    tunnel_tracker_heal_amount(unit.active_body_ledger.health.maximum, contained_frames, frames)
                }) {
                    // CPP TunnelTracker::healObject leaves source invalid.
                    self.apply_owned_healing_with_effects(unit_id, amount, None, effects)?;
                    if amount > 0.0 {
                        self.economy.infrastructure.tunnel_network.record_heal_tick();
                    }
                }
            }
        }

        // C++ GarrisonContain::update → healObjects when HealObjects=Yes.
        let mut garrison_jobs: Vec<(u32, Vec<ObjectId>)> = Vec::new();
        for obj in self.objects.registered_values() {
            if obj.thing().template.transport.contain_module.kind
                != crate::game_logic::ContainModuleKind::Garrison
            {
                continue;
            }
            if !obj.thing().template.transport.contain_module.heal_objects {
                continue;
            }
            if !obj.is_alive() || obj.status.under_construction {
                continue;
            }
            let occupants = obj.contained_units();
            if occupants.is_empty() {
                continue;
            }
            let frames = obj
                .thing()
                .template
                .transport.contain_module
                .frames_for_full_heal
                .unwrap_or(1);
            garrison_jobs.push((frames, occupants));
        }
        for (frames, occupants) in garrison_jobs {
            for unit_id in occupants {
                let enter_frame = self
                    .economy.infrastructure.tunnel_network
                    .contained_by_frame(unit_id)
                    .unwrap_or(self.timing.frame);
                let contained_frames = self.timing.frame.wrapping_sub(enter_frame);
                if let Some(amount) = self.objects.get(&unit_id).map(|unit| {
                    generals_sim::garrison::heal_single_amount(
                        unit.active_body_ledger.health.maximum,
                        contained_frames,
                        frames as f32,
                    )
                }) {
                    // CPP GarrisonContain::healSingleObject leaves source invalid.
                    self.apply_owned_healing_with_effects(unit_id, amount, None, effects)?;
                }
            }
        }
        Ok(())
    }

    /// C++ `TunnelTracker::getCurNemesis` object-validity half.
    pub(super) fn resolved_tunnel_nemesis(&mut self, player_id: u32) -> Option<ObjectId> {
        let Some(id) = self
            .economy.infrastructure.tunnel_network
            .get_cur_nemesis_id(player_id, self.timing.frame)
        else {
            return None;
        };
        let Some(obj) = self.objects.get(&id) else {
            self.economy.infrastructure.tunnel_network.clear_nemesis(player_id);
            return None;
        };
        if !obj.is_alive() || obj.status.effectively_dead || obj.is_effectively_stealthed() {
            self.economy.infrastructure.tunnel_network.clear_nemesis(player_id);
            return None;
        }
        Some(id)
    }

    pub(super) fn tick_tunnel_network_nemesis_with_effects(
        &mut self,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) {
        let tree_move_frame = self.timing.frame;
        use crate::game_logic::KindOf;
        use game_engine::common::game_common::Relationship;

        // C++ AITNGuardIdleState::lookForInnerTarget (goal victim first) then
        // TunnelContain::update last-damage write. TunnelContain.cpp:466 checks
        // `getLastDamageTimestamp() + LOGICFRAMES_PER_SECOND > getFrame()` (30 frames).
        let nemesis_recency_frames = game_engine::common::game_common::LOGICFRAMES_PER_SECOND;
        let mut writes: Vec<(u32, ObjectId, bool)> = Vec::new();
        for obj in self.objects.registered_values() {
            if !obj.is_alive() || obj.status.under_construction {
                continue;
            }
            let is_tunnel = obj.is_tunnel_network_style_container();
            if !is_tunnel {
                continue;
            }
            let player_id = obj.tunnel_system_key();
            if let Some(vid) = obj.targeting.target {
                writes.push((player_id, vid, false));
            }
            let Some(src) = obj.condition.damage.last_damage_source else {
                continue;
            };
            let Some(ts) = obj.active_body_ledger.last_damage_timestamp else {
                continue;
            };
            // C++ `if (info && info->m_noEffect) continue;` — status / subdual
            // / kill-pilot / kill-garrisoned do not rally the pool.
            if obj
                .active_body_ledger.last_damage_info_type
                .is_some_and(|t| !t.is_health_damaging())
            {
                continue;
            }
            if ts.saturating_add(nemesis_recency_frames) <= self.timing.frame {
                continue;
            }
            writes.push((player_id, src, true));
        }
        for (player_id, src, from_damage) in writes {
            let Some((v, s, inf, air, att_team, att_alive, att_owner, tunnel_rel_enemies)) = self
                .objects
                .get(&src)
                .map(|attacker| {
                    (
                        attacker.is_kind_of(KindOf::Vehicle),
                        attacker.is_kind_of(KindOf::Structure),
                        attacker.is_kind_of(KindOf::Infantry),
                        attacker.is_kind_of(KindOf::Aircraft),
                        attacker.team,
                        attacker.is_alive(),
                        attacker.owner_player_id,
                    )
                })
                .and_then(|(v, s, inf, air, att_team, att_alive, att_owner)| {
                    if !att_alive {
                        return None;
                    }
                    let tunnel = self.objects.registered_values().find(|o| {
                        o.tunnel_system_key() == player_id
                            && o.is_alive()
                            && (o.is_tunnel_network_style_container())
                    })?;
                    // C++ TunnelContain.cpp:472-473: only ENEMIES become tunnel nemesis
                    // (explicit Neutral player relationships must not be treated as hostile).
                    let enemies = match (tunnel.owner_player_id, att_owner) {
                        (Some(a), Some(b))
                            if self.roster.players.contains_key(&a) && self.roster.players.contains_key(&b) =>
                        {
                            self.player_relationship(a, b) == Relationship::Enemies
                        }
                        _ => {
                            tunnel.team != att_team
                                && tunnel.team != Team::Neutral
                                && att_team != Team::Neutral
                        }
                    };
                    Some((v, s, inf, air, att_team, att_alive, att_owner, enemies))
                })
            else {
                continue;
            };
            let _ = (att_team, att_alive, att_owner);
            if !tunnel_rel_enemies {
                continue;
            }
            // C++ lookForInnerTarget: getAbleToAttackSpecificObject(
            // ATTACK_TUNNEL_NETWORK_GUARD) before setNemesisID + team target.
            // Goal-object victims skip this gate (C++). Empty pool still writes
            // (TunnelContain::update).
            let able_guard = if from_damage {
                self.first_tn_guard_able_to_attack(player_id, src)
            } else {
                None
            };
            if from_damage && self.tn_guard_pool_has_occupants(player_id) && able_guard.is_none() {
                continue;
            }
            self.economy.infrastructure.tunnel_network
                .update_nemesis(player_id, src, v, s, inf, air, self.timing.frame);
            if let Some(gid) = able_guard {
                self.set_host_team_common_target(gid, Some(src));
            }
        }

        // C++ AITNGuardIdleState::update (AITNGuard.cpp:682-707):
        // lookForInnerTarget → findBestTunnel(nemesis) + isExitBusy +
        // exitObjectInAHurry; else if not contained → Return / enter nearest.
        let players: Vec<u32> = self.economy.infrastructure.tunnel_network.occupant_player_ids();
        for player_id in players {
            let Some(nemesis) = self.resolved_tunnel_nemesis(player_id) else {
                continue;
            };
            let Some(nemesis_pos) = self.objects.get(&nemesis).map(|o| o.get_position()) else {
                continue;
            };
            let passengers = self.economy.infrastructure.tunnel_network.contained_ids_for_player(player_id);
            let mut sally: Vec<(ObjectId, ObjectId)> = Vec::new();
            for &uid in passengers {
                let Some(unit) = self.objects.get(&uid) else {
                    continue;
                };
                if !unit.is_alive() || unit.targeting.target == Some(nemesis) {
                    continue;
                }
                if !self.is_tunnel_network_guard_unit(uid) {
                    continue;
                }
                // C++ findBestTunnel(ownerPlayer, nemesis->getPosition()).
                let Some(exit_tunnel) = self.find_best_tunnel(player_id, nemesis_pos) else {
                    continue;
                };
                // C++ goalExitInterface->isExitBusy() → STATE_SLEEP(0).
                if self.tunnel_exit_is_busy(exit_tunnel) {
                    continue;
                }
                sally.push((uid, exit_tunnel));
            }
            for (uid, exit_tunnel) in sally {
                let Some(birth) = self.objects.get(&uid).map(|unit| unit.display.visual_object_generation)
                else {
                    continue;
                };
                let epoch = self.view.visual_world_epoch;
                if !self.exit_tunnel_network_unit_with_effects(uid, exit_tunnel, effects) {
                    continue;
                }
                if !self.spawn_identity_matches(uid, birth, epoch) {
                    continue;
                }
                self.economy.infrastructure.tunnel_network.mark_sally(uid);
                let (start, mut door_end, layer, yaw, next_exit, exit_count) = self
                    .objects
                    .get(&exit_tunnel)
                    .map(|container| {
                        let n = container.transport_number_of_exit_paths();
                        let (start, end, next) =
                            self.open_contain_exit_path(
                                container, container.transit.passengers.exit_path_cursor, n, effects.pristine_bones,
                            );
                        (
                            start,
                            end,
                            container.motion.pathfind_layer,
                            container.get_orientation(),
                            next,
                            n,
                        )
                    })
                    .unwrap_or((nemesis_pos, nemesis_pos, 1, 0.0, Default::default(), 1));
                // OpenContain.cpp only advances m_whichExitPath when numberExits > 1.
                if exit_count > 1 {
                    if let Some(container) = self.objects.get_mut(&exit_tunnel) {
                        container.transit.passengers.exit_path_cursor = next_exit;
                    }
                }
                if let Some(container) = self.objects.get_mut(&exit_tunnel) {
                    let time = container.thing().template.transport.contain_module.door_open_time;
                    if time > 0 {
                        container.arm_containment_door(time);
                    }
                }
                {
                    if !self.set_owned_object_position_with_effects(
                        uid,
                        start,
                        tree_move_frame,
                        effects,
                    ) {
                        continue;
                    }
                    if let Some(unit) = self.objects.get_mut(&uid) {
                        unit.set_orientation_with_partition_owner(yaw, &mut self.partition_manager);
                    }
                    // OpenContain.cpp:1086 setLayer before adjustToPossibleDestination.
                    self.set_owned_pathfinder_layer(uid, layer);
                    if let Some(unit) = self.objects.get_mut(&uid) {
                        unit.motion.blocking.ignored_obstacle_id = None;
                    }
                }
                let _ = self.adjust_to_possible_destination(uid, &mut door_end);
                if let Some(unit) = self.objects.get_mut(&uid) {
                    // doQuickExit: path [end, end], guard machine stays locked.
                    unit.movement.path.clear();
                    unit.movement.path.push(door_end);
                    unit.movement.path.push(door_end);
                    unit.movement.path_cursor = unit.movement.path.cursor_start();
                    unit.movement.target_position = Some(door_end);
                    // AI_FOLLOW_EXITPRODUCTION_PATH (AIStates.cpp:3250-3273).
                    unit.set_can_path_through_units(true);
                    unit.motion.navigation.is_attack_path = false;
                    unit.set_adjust_destinations(false);
                    unit.refresh_follow_path_extra_distance();
                    unit.motion.collision.collision_interaction.ignore_collisions_with = None;
                    unit.motion.collision.ignore_collisions_until_frame = self.timing.frame.saturating_add(30);
                    unit.motion.blocking.ignored_obstacle_id = None;
                    // Install the temporary overlay before changing its host
                    // locomotion state so the nested Guard remains suspended.
                    unit.unit_ai_runtime
                        .set_quick_exit_deadline(Some(self.timing.frame.wrapping_add(300)));
                    unit.set_ai_state(
                        AIState::Moving,
                        self.timing.frame,
                        &mut crate::game_logic::ObjectAudio::queue(&mut self.queued_audio_events),
                    );
                    unit.set_status_moving(true);
                    {}
                }
                self.resolve_installed_path_layers(uid);
                self.register_path_goal(uid, door_end);
            }
        }

        // C++ AITNGuardIdleState no-target → AITNGuardReturnState
        // findBestTunnel(owner pos) + AIEnterState.
        let returning: Vec<ObjectId> = self.economy.infrastructure.tunnel_network.sally_unit_ids();
        for uid in returning {
            let Some((player_id, entering, pos)) = self.objects.get(&uid).and_then(|unit| {
                if !unit.is_alive() || unit.status.effectively_dead {
                    return None;
                }
                if unit.is_contained() {
                    return None;
                }
                Some((
                    unit.tunnel_system_key(),
                    matches!(unit.ai_state(), AIState::Entering),
                    unit.get_position(),
                ))
            }) else {
                self.economy.infrastructure.tunnel_network.clear_sally(uid);
                continue;
            };
            // AIStateMachine::updateStateMachine suspends the base Guard
            // while its temporary exit state continues, even if the tunnel
            // forgets its nemesis. Do not replace that route with Enter.
            if self
                .objects
                .get(&uid)
                .is_some_and(Object::has_guard_quick_exit_overlay)
            {
                continue;
            }
            if self.resolved_tunnel_nemesis(player_id).is_some() {
                continue;
            }
            if entering {
                continue;
            }
            // C++ Return::update does not consult the unit's current attack
            // target — only team victim / tracker nemesis. After chase the
            // machine always returns to findBestTunnel(owner pos).
            let Some(best) = self.find_best_tunnel(player_id, pos) else {
                continue;
            };
            if let Some(o) = self.objects.get_mut(&uid) {
                o.targeting.target = Some(best);
                o.set_order_target_with_operation(
                    Some(best),
                    &mut self.events.attack_events,
                    &mut crate::game_logic::ObjectAudio::queue(&mut self.queued_audio_events),
                    self.timing.frame,
                    &mut effects.reborrow_for_world(&mut self.partition_manager, &self.host_trigger_world, &self.team_factory),
                );
                o.set_ai_state(
                    AIState::Entering,
                    self.timing.frame,
                    &mut crate::game_logic::ObjectAudio::queue(&mut self.queued_audio_events),
                );
                o.motion.blocking.ignored_obstacle_id = Some(best);
            }
            if let Some(tpos) = self.objects.get(&best).map(|t| t.get_position()) {
                self.path_approach_with_state_ignoring(uid, tpos, AIState::Entering, Some(best));
            }
        }
    }

    /// C++ `findBestTunnel` (AITNGuard.cpp:84-105).
    fn find_best_tunnel(&self, player_id: u32, pos: glam::Vec3) -> Option<ObjectId> {
        let registered = self.economy.infrastructure.tunnel_network.tunnel_ids_for(player_id);
        let mut candidates: Vec<(ObjectId, f32, f32)> = Vec::new();
        if !registered.is_empty() {
            for &tid in registered {
                if let Some(t) = self.objects.get(&tid) {
                    if t.is_alive() && !t.status.sold && self.is_living_tunnel_network(t) {
                        let p = t.get_position();
                        candidates.push((tid, p.x, p.z));
                    }
                }
            }
        } else {
            for (id, o) in self.objects.registered() {
                if o.tunnel_system_key() == player_id
                    && o.is_alive()
                    && !o.status.sold
                    && self.is_living_tunnel_network(o)
                {
                    let p = o.get_position();
                    candidates.push((*id, p.x, p.z));
                }
            }
        }
        crate::game_logic::host_tunnel_network::find_best_tunnel_xz(candidates, pos.x, pos.z)
    }

    /// C++ `OpenContain::isExitBusy` is FALSE for TunnelContain.
    fn tunnel_exit_is_busy(&self, tunnel_id: ObjectId) -> bool {
        let Some(t) = self.objects.get(&tunnel_id) else {
            return true;
        };
        if !t.is_alive() || t.status.sold {
            return true;
        }
        if t.uses_transport_contain_exit_busy() {
            return t.is_transport_exit_busy(self.timing.frame);
        }
        false
    }

    fn is_living_tunnel_network(&self, obj: &crate::game_logic::Object) -> bool {
        obj.is_tunnel_network_style_container()
    }

    fn is_tunnel_network_guard_unit(&self, uid: ObjectId) -> bool {
        let Some(unit) = self.objects.get(&uid) else {
            return false;
        };
        let guard_is_tunnel = unit.active_guard_target().is_some_and(|gid| {
            self.objects
                .get(&gid)
                .is_some_and(|g| self.is_living_tunnel_network(g))
        });
        let is_defender =
            unit.plays(crate::game_logic::Role::TunnelDefender);
        guard_is_tunnel || is_defender
    }

    fn tn_guard_pool_has_occupants(&self, player_id: u32) -> bool {
        self.economy.infrastructure.tunnel_network
            .contained_ids_for_player(player_id)
            .iter()
            .any(|&uid| self.is_tunnel_network_guard_unit(uid))
    }

    /// C++ AITNGuardIdleState::lookForInnerTarget able-to-attack gate
    /// (`ATTACK_TUNNEL_NETWORK_GUARD`) over the shared pool.
    fn first_tn_guard_able_to_attack(
        &self,
        player_id: u32,
        victim_id: ObjectId,
    ) -> Option<ObjectId> {
        for &uid in self.economy.infrastructure.tunnel_network.contained_ids_for_player(player_id) {
            if !self.is_tunnel_network_guard_unit(uid) {
                continue;
            }
            match self.get_able_to_attack_specific_object(
                uid,
                victim_id,
                AbleToAttackType::TunnelNetworkGuard,
                false,
            ) {
                CanAttackResult::Possible | CanAttackResult::PossibleAfterMoving => {
                    return Some(uid);
                }
                _ => {}
            }
        }
        None
    }

    /// C++ `ChinookAIUpdate::isAvailableForSupplying` (ChinookAIUpdate.cpp:982-991).
    pub(super) fn collector_available_for_supplying(&self, object_id: ObjectId) -> bool {
        let Some(obj) = self.objects.get(&object_id) else {
            return false;
        };
        let is_chinook =
            obj.plays(crate::game_logic::Role::ChinookCollector)
                || obj.aircraft.chinook_ai.is_some()
                || obj.is_combat_chinook_style_container();
        let wanting = obj
            .aircraft.chinook_ai
            .as_ref()
            .is_some_and(|ai| ai.wanting_enter_or_exit);
        crate::game_logic::host_supply_gather::chinook_available_for_supplying(
            is_chinook,
            obj.contained_unit_ids().len(),
            wanting,
            obj.is_overlord_style_container(),
        )
    }

    /// C++ `WorkerAIUpdate::update` harvest branch (WorkerAIUpdate.cpp:283-287).
    pub(super) fn arm_worker_harvest_mine_clearing(&mut self, object_id: ObjectId) {
        let Some(obj) = self.objects.get_mut(&object_id) else {
            return;
        };
        let is_worker = obj.plays(crate::game_logic::Role::Worker);
        if !is_worker {
            return;
        }
        obj.set_weapon_condition_at_frame(8, true, self.timing.frame);
    }

    /// C++ / leftover WANTING update: cargo → center; empty → warehouse;
    /// neither → regroup. Never harvests while carrying.
    pub(super) fn route_supply_wanting(
        &mut self,
        object_id: ObjectId,
        team: Team,
        owner_player_id: Option<u32>,
        position: Vec3,
        can_move: bool,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        use crate::game_logic::host_supply_gather::{
            WantingDockTarget, legacy_worker_supply_boxes, wanting_dock_target,
        };
        let value_per_box = self.supply_box_value();
        let number_boxes = self.objects.get(&object_id).map_or(0, |object| {
            if object.thing().template.docking.supply_truck_metadata.is_some() {
                object.carried_supply_boxes()
            } else if object.carried_supply_boxes() > 0 {
                object.carried_supply_boxes()
            } else {
                legacy_worker_supply_boxes(object.work.stored_resources.supplies, value_per_box)
            }
        });
        if let Some(obj) = self.objects.get_mut(&object_id) {
            obj.work.supply.truck_state = SupplyTruckState::Wanting;
        }
        match wanting_dock_target(number_boxes) {
            WantingDockTarget::Center => {
                self.begin_return_to_supply_center(
                    object_id, team, owner_player_id, position, can_move, effects,
                )?;
            }
            WantingDockTarget::Warehouse => {
                let scan = self.collector_warehouse_scan(object_id, owner_player_id);
                if let Some(next) =
                    self.find_nearest_harvestable_supply_within(team, position, scan, object_id)
                {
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
                            &mut crate::game_logic::ScriptPresentationEffects::default()
                                .reborrow_for_world(&mut self.partition_manager, &self.host_trigger_world, &self.team_factory),
                        );
                        obj.work.supply.truck_state = SupplyTruckState::Wanting;
                    }
                    self.set_ai_state_decision_aware_for_ai(object_id, AIState::Gathering)?;
                    if warehouse {
                        let _claimed = self.try_claim_dock(next, object_id, effects.pristine_bones)?;
                    } else if let Some(dest) = self.objects.get(&next).map(|s| s.get_position()) {
                        self.path_approach_with_state(object_id, dest, AIState::Gathering);
                    }
                    return Ok(());
                }
                self.begin_supply_regroup(object_id, team, owner_player_id, position)?;
            }
        }
        Ok(())
    }

    /// C++ Idle `isForcedIntoWantingState` → Wanting, and Regrouping success → Wanting.
    pub(super) fn tick_supply_force_wanting(
        &mut self,
        object_id: ObjectId,
        team: Team,
        owner_player_id: Option<u32>,
        position: Vec3,
        can_move: bool,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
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
        let still_moving =
            obj.status.moving || obj.movement.path_cursor.current().is_some();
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
        self.route_supply_wanting(object_id, team, owner_player_id, position, can_move, effects)?;
        Ok(())
    }

    pub(super) fn collector_warehouse_scan(
        &self,
        object_id: ObjectId,
        owner_player_id: Option<u32>,
    ) -> Option<f32> {
        let authored = self
            .objects
            .get(&object_id)
            .and_then(|object| object.thing().template.docking.supply_truck_metadata)
            .map(|metadata| metadata.warehouse_scan_distance)?;
        let is_computer =
            owner_player_id.is_some_and(|pid| self.behavior.ai_manager.ai_players.contains_key(&pid));
        Some(crate::game_logic::host_supply_gather::warehouse_scan_distance(authored, is_computer))
    }

    pub(super) fn begin_supply_regroup(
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
            if matches!(obj.ai_state(), AIState::ReturningResources | AIState::Gathering) {
                let mut audio = crate::game_logic::ObjectAudio::queue(&mut self.queued_audio_events);
                obj.stop_moving(&mut audio);
                obj.clear_target(&mut audio);
            }
        }
        self.set_ai_state_decision_aware_for_ai(object_id, AIState::Idle)?;
        let Some((dest_pos, radius)) = self.find_supply_regroup_target(team, owner_player_id, from)
        else {
            return Ok(());
        };
        let truck_r = self
            .objects
            .get(&object_id)
            .map(|obj| {
                if (*obj.geometry_info()).authored {
                    (*obj.geometry_info()).bounding_circle_radius()
                } else {
                    obj.display.selection_radius
                }
            })
            .unwrap_or(0.0);
        let dx = dest_pos.x - from.x;
        let dz = dest_pos.z - from.z;
        let center_dist = (dx * dx + dz * dz).sqrt();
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
                    let r = o.display.selection_radius.max(0.0) + DOZER_FIND_POSITION_OVERLAP_SPHERE;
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
        let mut best_cash: Option<(f32, Vec3, f32)> = None;
        let mut best_cc: Option<(f32, Vec3, f32)> = None;
        let mut best_struct: Option<(f32, Vec3, f32)> = None;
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
            let pos = obj.get_position();
            let radius = if (*obj.geometry_info()).authored {
                (*obj.geometry_info()).bounding_circle_radius()
            } else {
                obj.display.selection_radius
            };
            let dx = pos.x - from.x;
            let dz = pos.z - from.z;
            let dist2 = dx * dx + dz * dz;
            let is_cash = obj.is_kind_of(KindOf::SupplyCenter)
                || obj.is_kind_of(KindOf::FSSupplyCenter)
                || obj.thing().template.docking.dock_kind == crate::game_logic::DockKind::SupplyCenter;
            let is_cc = obj.is_kind_of(KindOf::CommandCenter);
            let is_struct = obj.is_kind_of(KindOf::Structure);
            if is_cash && best_cash.is_none_or(|(d, _, _)| dist2 < d) {
                best_cash = Some((dist2, pos, radius));
            }
            if is_cc && best_cc.is_none_or(|(d, _, _)| dist2 < d) {
                best_cc = Some((dist2, pos, radius));
            }
            if is_struct && best_struct.is_none_or(|(d, _, _)| dist2 < d) {
                best_struct = Some((dist2, pos, radius));
            }
        }
        best_cash
            .or(best_cc)
            .or(best_struct)
            .map(|(_, pos, radius)| (pos, radius))
    }
}
