//! C++ HealContain and TunnelContain update behavior.
use super::super::super::*;
use crate::game_logic::host_tunnel_network::{
    TUNNEL_FULL_HEAL_FRAMES, find_best_tunnel_xz, heal_contain_done, tunnel_tracker_heal_amount,
};
use crate::game_logic::{KindOf, ScriptPresentationEffects};
use game_engine::common::game_common::{LOGICFRAMES_PER_SECOND, Relationship};
use smallvec::SmallVec;

#[derive(Clone, Copy)]
enum Healing {
    Pad(ObjectId),
    Tunnel,
    Garrison,
}

enum Threat {
    Goal,
    Damage,
}

fn valid_nemesis(unit: &Object) -> bool {
    unit.is_alive() && !unit.is_effectively_stealthed()
}

fn recent_damager(tunnel: &Object, frame: u32) -> Option<ObjectId> {
    let body = &tunnel.active_body_ledger;
    if body
        .last_damage_timestamp?
        .saturating_add(LOGICFRAMES_PER_SECOND)
        <= frame
        || body
            .last_damage_info_type
            .is_some_and(|damage| !damage.is_health_damaging())
    {
        return None;
    }
    tunnel.condition.damage.last_damage_source
}

impl GameLogic {
    #[cfg(test)]
    pub(super) fn tick_heal_contain_and_tunnel(&mut self) -> generals_sim::GameLogicResult<()> {
        self.tick_heal_contain_and_tunnel_with_effects(&mut Default::default())
    }

    pub(super) fn tick_heal_contain_and_tunnel_with_effects(
        &mut self,
        effects: &mut ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        // C++ GarrisonContain::update: drop effectively-dead occupants so
        // FIREPOINT/STATION slots free before survivors pick a window.
        use crate::game_logic::buildings::BuildingBehavior;
        let dirty_garrisons = BuildingBehavior::sweep_dead_garrison_occupants_with_partition_owner(
            &mut self.objects,
            self.timing.frame,
            &mut self.events.ownership_events,
            &mut self.partition_manager,
        );
        for cid in dirty_garrisons {
            self.recalc_garrison_apparent_controller_with_effects(cid, effects)?;
        }

        // Freeze each local roster before its first Body callback. Exiting a
        // pad can change who is present when a later phase starts.
        let mut patients = SmallVec::<[(ObjectId, u32, Healing); 16]>::new();
        for pad in self.objects.registered_values() {
            let module = &pad.thing().template.transport.contain_module;
            if module.kind.is_heal_contain() && pad.is_alive() && !pad.status.under_construction {
                let frames = module.frames_for_full_heal.unwrap_or(0);
                patients.extend(
                    pad.contained_unit_ids()
                        .iter()
                        .map(|&id| (id, frames, Healing::Pad(pad.id))),
                );
            }
        }
        for (id, frames, source) in patients.drain(..) {
            self.heal_passenger(id, frames, source, effects)?;
        }

        // TunnelContain.cpp:441-459. Even unfinished entrances tick the
        // shared pool, once per entrance, each with its own authored duration.
        let entrances: SmallVec<[(u32, u32); 8]> = self
            .objects
            .registered_values()
            .filter(|t| t.is_tunnel_network_style_container() && t.is_alive())
            .map(|t| {
                let frames = t
                    .thing()
                    .template
                    .transport
                    .contain_module
                    .frames_for_full_heal;
                (
                    t.tunnel_system_key(),
                    frames.unwrap_or(TUNNEL_FULL_HEAL_FRAMES),
                )
            })
            .collect();
        for (player, frames) in entrances {
            let pool = self
                .economy
                .infrastructure
                .tunnel_network
                .contained_ids_for_player(player);
            patients.extend(pool.iter().map(|&id| (id, frames, Healing::Tunnel)));
            for (id, frames, source) in patients.drain(..) {
                self.heal_passenger(id, frames, source, effects)?;
            }
        }

        for garrison in self.objects.registered_values() {
            let module = &garrison.thing().template.transport.contain_module;
            if module.kind == crate::game_logic::ContainModuleKind::Garrison
                && module.heal_objects
                && garrison.is_alive()
                && !garrison.status.under_construction
            {
                let frames = module.frames_for_full_heal.unwrap_or(1);
                patients.extend(
                    garrison
                        .contained_unit_ids()
                        .iter()
                        .map(|&id| (id, frames, Healing::Garrison)),
                );
            }
        }
        for (id, frames, source) in patients {
            self.heal_passenger(id, frames, source, effects)?;
        }
        Ok(())
    }

    fn heal_passenger(
        &mut self,
        id: ObjectId,
        frames: u32,
        healing: Healing,
        effects: &mut ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        let entered = self
            .economy
            .infrastructure
            .tunnel_network
            .contained_by_frame(id)
            .unwrap_or(self.timing.frame);
        let elapsed = self.timing.frame.wrapping_sub(entered);
        if let Some(unit) = self.objects.get(&id) {
            let max = unit.active_body_ledger.health.maximum;
            let amount = match healing {
                Healing::Garrison => {
                    generals_sim::garrison::heal_single_amount(max, elapsed, frames as f32)
                }
                _ => tunnel_tracker_heal_amount(max, elapsed, frames),
            };
            // Only HealContain identifies the healer. Body callbacks must
            // complete before an automatic exit or the next passenger.
            let source = match healing {
                Healing::Pad(pad) => Some(pad),
                _ => None,
            };
            self.apply_owned_healing_with_effects(id, amount, source, effects)?;
            if amount > 0.0 && !matches!(healing, Healing::Garrison) {
                self.economy
                    .infrastructure
                    .tunnel_network
                    .record_heal_tick();
                if source.is_some() {
                    self.record_heal_pad_heal();
                }
            }
        }
        if let Healing::Pad(pad) = healing
            && heal_contain_done(elapsed, frames)
        {
            self.walk_unit_via_open_contain_exit_with_effects(id, pad, effects);
            let network = &mut self.economy.infrastructure.tunnel_network;
            network.clear_contained_by_frame(id);
            network.record_heal_auto_exit();
        }
        Ok(())
    }

    pub(super) fn resolved_tunnel_nemesis(&mut self, player_id: u32) -> Option<ObjectId> {
        self.economy
            .infrastructure
            .tunnel_network
            .get_cur_nemesis_validated(player_id, self.timing.frame, |id| {
                self.objects.get(&id).is_some_and(valid_nemesis)
            })
    }

    pub(super) fn tick_tunnel_network_nemesis_with_effects(
        &mut self,
        effects: &mut ScriptPresentationEffects<'_>,
    ) {
        // Keep registration order and report an entrance's current attack
        // goal before its last damaging hit (AITNGuard.cpp:200-227).
        let mut reports = SmallVec::<[(ObjectId, ObjectId, Threat); 8]>::new();
        for tunnel in self.objects.registered_values() {
            if !tunnel.is_tunnel_network_style_container()
                || !tunnel.is_alive()
                || tunnel.status.under_construction
            {
                continue;
            }
            if let Some(goal) = tunnel.targeting.target {
                reports.push((tunnel.id, goal, Threat::Goal));
            }
            if let Some(source) = recent_damager(tunnel, self.timing.frame) {
                reports.push((tunnel.id, source, Threat::Damage));
            }
        }
        for (entrance, victim, threat) in reports {
            self.report_tunnel_threat(entrance, victim, threat);
        }
        for player in self
            .economy
            .infrastructure
            .tunnel_network
            .occupant_player_ids()
        {
            self.dispatch_tunnel_guards(player, effects);
        }
        for id in self.economy.infrastructure.tunnel_network.sally_unit_ids() {
            self.return_tunnel_guard(id, effects);
        }
    }

    fn report_tunnel_threat(&mut self, entrance: ObjectId, target: ObjectId, threat: Threat) {
        let Some(tunnel) = self.objects.get(&entrance) else {
            return;
        };
        let Some(attacker) = self.objects.get(&target).filter(|o| o.is_alive()) else {
            return;
        };
        // TunnelContain.cpp:472. An explicit neutral relationship wins over
        // the fallback for objects without an admitted player.
        let enemies = match (tunnel.owner_player_id, attacker.owner_player_id) {
            (Some(a), Some(b))
                if self.roster.players.contains_key(&a) && self.roster.players.contains_key(&b) =>
            {
                self.player_relationship(a, b) == Relationship::Enemies
            }
            _ => {
                tunnel.team != attacker.team
                    && tunnel.team != Team::Neutral
                    && attacker.team != Team::Neutral
            }
        };
        if !enemies {
            return;
        }

        let player = tunnel.tunnel_system_key();
        let mut responder = None;
        if matches!(threat, Threat::Damage) {
            // An empty guard pool still records damage. If guards are
            // present, the first able one owns the common team target.
            let mut guards = self.tunnel_guards(player).map(|u| u.id).peekable();
            if guards.peek().is_some() {
                responder = guards.find(|&id| {
                    matches!(
                        self.get_able_to_attack_specific_object(
                            id,
                            target,
                            AbleToAttackType::TunnelNetworkGuard,
                            false
                        ),
                        CanAttackResult::Possible | CanAttackResult::PossibleAfterMoving
                    )
                });
                if responder.is_none() {
                    return;
                }
            }
        }
        // TunnelTracker.cpp:87-129 validates the *current* nemesis before
        // accepting another report, including a replacement in this frame.
        self.economy
            .infrastructure
            .tunnel_network
            .update_nemesis_validated(
                player,
                target,
                attacker.is_kind_of(KindOf::Vehicle),
                attacker.is_kind_of(KindOf::Structure),
                attacker.is_kind_of(KindOf::Infantry),
                attacker.is_kind_of(KindOf::Aircraft),
                self.timing.frame,
                |id| self.objects.get(&id).is_some_and(valid_nemesis),
            );
        if let Some(id) = responder {
            self.set_host_team_common_target(id, Some(target));
        }
    }

    fn tunnel_guards(&self, player: u32) -> impl Iterator<Item = &Object> {
        self.economy
            .infrastructure
            .tunnel_network
            .contained_ids_for_player(player)
            .iter()
            .filter_map(|id| self.objects.get(id))
            .filter(|unit| {
                unit.plays(crate::game_logic::Role::TunnelDefender)
                    || unit
                        .active_guard_target()
                        .and_then(|guard| self.objects.get(&guard))
                        .is_some_and(Object::is_tunnel_network_style_container)
            })
    }

    fn dispatch_tunnel_guards(&mut self, player: u32, effects: &mut ScriptPresentationEffects<'_>) {
        let Some(enemy) = self.resolved_tunnel_nemesis(player) else {
            return;
        };
        let Some(position) = self.objects.get(&enemy).map(Object::get_position) else {
            return;
        };
        let guards: SmallVec<[ActorHandle; 8]> = self
            .tunnel_guards(player)
            .filter(|unit| unit.is_alive() && unit.targeting.target != Some(enemy))
            .filter_map(|unit| self.objects.handle(unit.id))
            .collect();
        if guards.is_empty() {
            return;
        }
        // All guards use the same exit and busy state before any callback.
        let Some(exit) = self
            .find_best_tunnel(player, position)
            .and_then(|id| self.objects.handle(id))
        else {
            return;
        };
        if self.objects.resolve(&exit).is_none_or(|t| {
            t.uses_transport_contain_exit_busy() && t.is_transport_exit_busy(self.timing.frame)
        }) {
            return;
        }
        let frame = self.timing.frame;
        for guard in guards {
            if self.objects.resolve(&exit).is_none() {
                break;
            }
            if self.objects.resolve(&guard).is_none() {
                continue;
            }
            self.sally_tunnel_guard(&guard, &exit, position, frame, effects);
        }
    }

    fn sally_tunnel_guard(
        &mut self,
        guard: &ActorHandle,
        exit: &ActorHandle,
        position: Vec3,
        frame: u32,
        effects: &mut ScriptPresentationEffects<'_>,
    ) {
        let uid = guard.id();
        if !self.exit_tunnel_network_unit_with_effects(uid, exit.id(), effects)
            || self.objects.resolve(guard).is_none()
        {
            return;
        }
        self.economy.infrastructure.tunnel_network.mark_sally(uid);
        let (start, mut end, layer, yaw) = if let Some(container) = self.objects.resolve(exit) {
            let count = container.transport_number_of_exit_paths();
            let (start, end, next) = self.open_contain_exit_path(
                container,
                container.transit.passengers.exit_path_cursor,
                count,
                effects.pristine_bones,
            );
            let layer = container.motion.pathfind_layer;
            let yaw = container.get_orientation();
            let time = container
                .thing()
                .template
                .transport
                .contain_module
                .door_open_time;
            if let Some(container) = self.objects.resolve_mut(exit) {
                if count > 1 {
                    container.transit.passengers.exit_path_cursor = next;
                }
                if time > 0 {
                    container.arm_containment_door(time);
                }
            }
            (start, end, layer, yaw)
        } else {
            (position, position, 1, 0.0)
        };
        if !self.set_owned_object_position_with_effects(uid, start, frame, effects) {
            return;
        }
        let Some(unit) = self.objects.resolve_mut(guard) else {
            return;
        };
        unit.set_orientation_with_partition_owner(yaw, &mut self.partition_manager);
        // OpenContain.cpp:1086 sets the layer before adjusting the destination.
        self.set_owned_pathfinder_layer(uid, layer);
        if let Some(unit) = self.objects.resolve_mut(guard) {
            unit.motion.blocking.ignored_obstacle_id = None;
        }
        // If the pathfinder cannot improve the door endpoint, keep it.
        self.adjust_to_possible_destination(uid, &mut end);
        let Some(unit) = self.objects.resolve_mut(guard) else {
            return;
        };
        // doQuickExit suspends the nested Guard across the two-point path.
        unit.movement.path.clear();
        unit.movement.path.push(end);
        unit.movement.path.push(end);
        unit.movement.path_cursor = unit.movement.path.cursor_start();
        unit.movement.target_position = Some(end);
        unit.set_can_path_through_units(true);
        unit.motion.navigation.is_attack_path = false;
        unit.set_adjust_destinations(false);
        unit.refresh_follow_path_extra_distance();
        unit.motion
            .collision
            .collision_interaction
            .ignore_collisions_with = None;
        unit.motion.collision.ignore_collisions_until_frame = self.timing.frame.saturating_add(30);
        unit.unit_ai_runtime
            .set_quick_exit_deadline(Some(self.timing.frame.wrapping_add(300)));
        unit.set_ai_state(
            AIState::Moving,
            self.timing.frame,
            &mut crate::game_logic::ObjectAudio::queue(&mut self.queued_audio_events),
        );
        unit.set_status_moving(true);
        self.resolve_installed_path_layers(uid);
        self.register_path_goal(uid, end);
    }

    fn return_tunnel_guard(&mut self, uid: ObjectId, effects: &mut ScriptPresentationEffects<'_>) {
        let Some(unit) = self
            .objects
            .get(&uid)
            .filter(|u| u.is_alive() && !u.is_contained())
        else {
            self.economy.infrastructure.tunnel_network.clear_sally(uid);
            return;
        };
        // Temporary exits suspend the Guard even if its target disappears.
        if unit.has_guard_quick_exit_overlay() {
            return;
        }
        let player = unit.tunnel_system_key();
        let entering = unit.ai_state() == AIState::Entering;
        let pos = unit.get_position();
        if self.resolved_tunnel_nemesis(player).is_some() || entering {
            return;
        }
        let Some(best) = self.find_best_tunnel(player, pos) else {
            return;
        };
        if let Some(unit) = self.objects.get_mut(&uid) {
            let mut audio = crate::game_logic::ObjectAudio::queue(&mut self.queued_audio_events);
            unit.targeting.target = Some(best);
            unit.set_order_target_with_operation(
                Some(best),
                &mut self.events.attack_events,
                &mut audio,
                self.timing.frame,
                &mut effects.reborrow_for_world(
                    &mut self.partition_manager,
                    &self.host_trigger_world,
                    &self.team_factory,
                ),
            );
            unit.set_ai_state(AIState::Entering, self.timing.frame, &mut audio);
            unit.motion.blocking.ignored_obstacle_id = Some(best);
        }
        if let Some(tpos) = self.objects.get(&best).map(Object::get_position) {
            self.path_approach_with_state_ignoring(uid, tpos, AIState::Entering, Some(best));
        }
    }

    /// AITNGuard.cpp:84-105. Preserve entrance order on equal distances.
    fn find_best_tunnel(&self, player: u32, pos: Vec3) -> Option<ObjectId> {
        let registered = self
            .economy
            .infrastructure
            .tunnel_network
            .tunnel_ids_for(player);
        let candidate = |t: &Object| {
            if !t.is_tunnel_network_style_container() || !t.is_alive() || t.status.sold {
                return None;
            }
            let p = t.get_position();
            Some((t.id, p.x, p.z))
        };
        if registered.is_empty() {
            let owned = self
                .objects
                .registered_values()
                .filter(|t| t.tunnel_system_key() == player)
                .filter_map(candidate);
            find_best_tunnel_xz(owned, pos.x, pos.z)
        } else {
            let entrances = registered
                .iter()
                .filter_map(|id| self.objects.get(id))
                .filter_map(candidate);
            find_best_tunnel_xz(entrances, pos.x, pos.z)
        }
    }
}
