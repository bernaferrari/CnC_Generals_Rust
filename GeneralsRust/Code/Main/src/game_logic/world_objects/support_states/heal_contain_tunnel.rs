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
}
