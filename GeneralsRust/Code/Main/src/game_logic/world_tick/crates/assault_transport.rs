//! AssaultTransportAIUpdate member tracking, eject/retrieve ticks, and final orders.
use super::*;

/// Close enough to where the attack-move was sent.
const THERE: f32 = 40.;

impl GameLogic {
    #[cfg(test)]
    /// C++ AssaultTransportAIUpdate wounded-retrieve + healthy re-exit.
    pub fn tick_assault_transport_updates(&mut self) -> generals_sim::GameLogicResult<()> {
        self.tick_assault_transport_updates_with_effects(&mut Default::default())
    }
    pub(crate) fn tick_assault_transport_updates_with_effects(
        &mut self,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        use crate::game_logic::host_troop_crawler::{
            is_assault_member_healthy, is_assault_member_wounded,
        };

        let crawler_ids: Vec<ObjectId> = self
            .objects
            .awake()
            .filter(|(_, o)| {
                o.is_troop_crawler_style_container()
                    && o.transit.passengers.assault_transport
                        .as_ref()
                        .map(|a| a.active)
                        .unwrap_or(false)
            })
            .map(|(id, _)| *id)
            .collect();

        for crawler_id in crawler_ids {
            // C++ update: isEffectivelyDead → giveFinalOrders + sleep forever.
            let crawler_dead = self
                .objects
                .get(&crawler_id)
                .map(|c| !c.is_alive())
                .unwrap_or(true);
            if crawler_dead {
                self.assault_transport_give_final_orders(crawler_id);
                continue;
            }

            self.assault_transport_prune_members(crawler_id);
            self.assault_transport_add_new_members(crawler_id);

            if self.assault_transport_is_attack_pointless(crawler_id) {
                // C++ aiIdle(CMD_FROM_AI) — idle the transport only.
                self.set_ai_state_decision_aware_with_effects(crawler_id, AIState::Idle, effects)?;
                if let Some(c) = self.objects.get_mut(&crawler_id) {
                    c.set_status_attacking(false);
                }
                continue;
            }

            let (target_raw, members, member_new, is_attack_move, is_attack_object, goal) = {
                let Some(c) = self.objects.get(&crawler_id) else {
                    continue;
                };
                let Some(a) = c.transit.passengers.assault_transport.as_ref() else {
                    continue;
                };
                (
                    a.designated_target,
                    a.member_ids.clone(),
                    a.member_new.clone(),
                    a.is_attack_move,
                    a.is_attack_object,
                    a.attack_move_goal_pos,
                )
            };

            let target_id = target_raw.and_then(|raw| {
                let id = ObjectId(raw);
                self.objects.get(&id).filter(|t| t.is_alive()).map(|_| id)
            });

            if let Some(target_id) = target_id {
                for (idx, mid_raw) in members.iter().copied().enumerate() {
                    let mid = ObjectId(mid_raw);
                    let Some(member) = self.objects.get(&mid) else {
                        continue;
                    };
                    if !member.is_alive() {
                        continue;
                    }
                    let contained = member.transit.contained_by == Some(crawler_id);
                    let wounded =
                        is_assault_member_wounded(member.active_body_ledger.health.current, member.active_body_ledger.health.maximum);
                    let healthy =
                        is_assault_member_healthy(member.active_body_ledger.health.current, member.active_body_ledger.health.maximum);
                    let is_new = member_new.get(idx).copied().unwrap_or(false);
                    let already_enter = matches!(member.ai_state(), AIState::Entering);

                    if contained {
                        // C++: healthy contained eject only when !m_newMember.
                        // aiExit → OpenContain ExitStart/End walk, not a 6wu pop.
                        if healthy && !is_new {
                            self.assault_transport_ai_exit_with_effects(mid, crawler_id, effects);
                            self.logistics.transports.troop_crawler.record_healthy_redeploy();
                        }
                        continue;
                    }

                    if wounded {
                        // C++: wounded uncontained members aiEnter unless already AI_ENTER.
                        if !already_enter {
                            self.assault_transport_ai_enter(mid, crawler_id);
                            self.logistics.transports.troop_crawler.record_wounded_retrieve();
                        }
                        continue;
                    }

                    if let Some(unit) = self.objects.get(&mid) {
                        if unit.targeting.target != Some(target_id) {
                            let _ = self.apply_engagement_decision_aware(mid, target_id);
                        }
                    }
                }
            } else if is_attack_move
                && self.objects.get(&crawler_id).is_some_and(|c| {
                    c.ai_state() != AIState::AttackMoving
                        && c.distance_to_pos(Vec3::from(goal)) < THERE
                })
            {
                // The ride is over: take the squad back aboard and wait.
                self.assault_transport_on_player_idle(crawler_id);
            } else if is_attack_move {
                // C++: target gone + attack-move → continue aiAttackMoveToPosition.
                let already = self
                    .objects
                    .get(&crawler_id)
                    .map(|c| matches!(c.ai_state(), AIState::AttackMoving))
                    .unwrap_or(false);
                if !already {
                    let dest = Vec3::new(goal[0], goal[1], goal[2]);
                    if let Some(c) = self.objects.get_mut(&crawler_id) {
                        let landed_chinook = c.aircraft.chinook_ai.as_ref().is_some_and(|ai| {
                            ai.flight_status
                                == generals_sim::chinook::ChinookFlightStatus::Landed
                        });
                        c.motion.navigation.is_final_goal = !c.is_parachuting()
                            && !landed_chinook
                            && !(c.aircraft.chinook_ai.is_some() && c.motion.navigation.allow_invalid_position)
                            && c.adjust_destinations();
                        c.motion.blocking.num_frames_blocked = 0;
                        c.motion.blocking.is_blocked_and_stuck = false;
                        c.set_status_moving(true);
                    }
                    let _ = self.assign_unit_path(crawler_id, dest, &[]);
                    if let Some(c) = self.objects.get_mut(&crawler_id) {
                        c.set_auto_acquire_when_idle(true);
                        c.motion.navigation.requested_destination = Some(dest);
                        c.set_ai_state(
                            AIState::AttackMoving,
                            self.timing.frame,
                            &mut crate::game_logic::ObjectAudio::queue(
                                &mut self.queued_audio_events,
                            ),
                        );
                    }
                }
            } else if is_attack_object {
                // C++: target gone + attack-object → retrieveMembers.
                self.assault_transport_retrieve_members(crawler_id);
            }
        }
        Ok(())
    }

    /// C++ `aiDoCommand` Attack — reset new-member flags so a fresh order can eject.
    pub fn assault_transport_on_player_attack(&mut self, id: ObjectId) {
        let Some(c) = self.objects.get_mut(&id) else {
            return;
        };
        if !c.is_troop_crawler_style_container() {
            return;
        }
        if let Some(a) = c.transit.passengers.assault_transport.as_mut() {
            a.on_player_attack();
        }
    }

    /// C++ `aiDoCommand` AttackMove.
    pub fn assault_transport_on_player_attack_move(&mut self, id: ObjectId, dest: Vec3) {
        let Some(c) = self.objects.get_mut(&id) else {
            return;
        };
        if !c.is_troop_crawler_style_container() {
            return;
        }
        match c.transit.passengers.assault_transport.as_mut() {
            Some(a) => a.on_player_attack_move([dest.x, dest.y, dest.z]),
            None => {
                let mut a =
                    crate::game_logic::host_troop_crawler::HostAssaultTransportState::default();
                a.on_player_attack_move([dest.x, dest.y, dest.z]);
                c.transit.passengers.assault_transport = Some(Box::new(a));
            }
        }
    }

    /// C++ `aiDoCommand` IDLE: retrieveMembers then reset.
    pub fn assault_transport_on_player_idle(&mut self, id: ObjectId) {
        let active = self
            .objects
            .get(&id)
            .and_then(|c| c.transit.passengers.assault_transport.as_ref())
            .map(|a| a.active)
            .unwrap_or(false);
        if !active {
            return;
        }
        if !self
            .objects
            .get(&id)
            .map(|c| c.is_troop_crawler_style_container())
            .unwrap_or(false)
        {
            return;
        }
        self.assault_transport_retrieve_members(id);
        if let Some(c) = self.objects.get_mut(&id) {
            if let Some(a) = c.transit.passengers.assault_transport.as_mut() {
                a.clear();
            }
        }
    }

    /// C++ giveFinalOrders: transfer the original order as CMD_FROM_PLAYER.
    pub fn assault_transport_give_final_orders(&mut self, crawler_id: ObjectId) {
        use crate::game_logic::host_command_button_hunt::HUNT_CMD_FROM_PLAYER;

        let snapshot = {
            let Some(c) = self.objects.get(&crawler_id) else {
                return;
            };
            let Some(a) = c.transit.passengers.assault_transport.as_ref() else {
                return;
            };
            if a.final_orders_given || !a.active {
                return;
            }
            (
                a.member_ids.clone(),
                a.is_attack_object,
                a.is_attack_move,
                a.designated_target,
                a.attack_move_goal_pos,
            )
        };
        if let Some(c) = self.objects.get_mut(&crawler_id) {
            if let Some(a) = c.transit.passengers.assault_transport.as_mut() {
                a.final_orders_given = true;
                a.active = false;
            }
        }

        let (members, is_attack_object, is_attack_move, target_raw, goal) = snapshot;
        let target_id = target_raw.and_then(|raw| {
            let id = ObjectId(raw);
            self.objects.get(&id).filter(|t| t.is_alive()).map(|_| id)
        });

        for mid_raw in members {
            let mid = ObjectId(mid_raw);
            let Some(member) = self.objects.get(&mid) else {
                continue;
            };
            if !member.is_alive() {
                continue;
            }
            if is_attack_object {
                if let Some(target_id) = target_id {
                    let engaged = self.apply_engagement_decision_aware(mid, target_id);
                    if let Some(unit) = self.objects.get_mut(&mid) {
                        unit.orders.last_command_source = HUNT_CMD_FROM_PLAYER;
                        if !engaged {
                            unit.set_target_with_operation(
                                Some(target_id),
                                &mut self.events.attack_events,
                                &mut crate::game_logic::ObjectAudio::queue(
                                    &mut self.queued_audio_events,
                                ),
                                self.timing.frame,
                                &mut crate::game_logic::ScriptPresentationEffects::default()
                                    .reborrow_for_world(&mut self.partition_manager, &self.host_trigger_world, &self.team_factory),
                            );
                        }
                    }
                }
            } else if is_attack_move {
                let dest = Vec3::new(goal[0], goal[1], goal[2]);
                if let Some(unit) = self.objects.get_mut(&mid) {
                    let landed_chinook = unit.aircraft.chinook_ai.as_ref().is_some_and(|ai| {
                        ai.flight_status
                            == generals_sim::chinook::ChinookFlightStatus::Landed
                    });
                    unit.motion.navigation.is_final_goal = !unit.is_parachuting()
                        && !landed_chinook
                        && !(unit.aircraft.chinook_ai.is_some() && unit.motion.navigation.allow_invalid_position)
                        && unit.adjust_destinations();
                    unit.motion.blocking.num_frames_blocked = 0;
                    unit.motion.blocking.is_blocked_and_stuck = false;
                    unit.set_status_moving(true);
                }
                let _ = self.assign_unit_path(mid, dest, &[]);
                if let Some(unit) = self.objects.get_mut(&mid) {
                    unit.set_auto_acquire_when_idle(true);
                    unit.motion.navigation.requested_destination = Some(dest);
                    unit.set_ai_state(
                        AIState::AttackMoving,
                        self.timing.frame,
                        &mut crate::game_logic::ObjectAudio::queue(&mut self.queued_audio_events),
                    );
                    unit.orders.last_command_source = HUNT_CMD_FROM_PLAYER;
                }
            } else if let Some(unit) = self.objects.get_mut(&mid) {
                unit.orders.last_command_source = HUNT_CMD_FROM_PLAYER;
            }
        }
    }

    /// C++ retrieveMembers: outside members `aiEnter` the crawler.
    pub fn assault_transport_retrieve_members(&mut self, crawler_id: ObjectId) {
        let members = {
            let Some(c) = self.objects.get(&crawler_id) else {
                return;
            };
            let Some(a) = c.transit.passengers.assault_transport.as_ref() else {
                return;
            };
            a.member_ids.clone()
        };
        for mid_raw in members {
            let mid = ObjectId(mid_raw);
            let Some(member) = self.objects.get(&mid) else {
                continue;
            };
            if !member.is_alive() {
                continue;
            }
            if member.transit.contained_by == Some(crawler_id) {
                continue;
            }
            // C++: skip if already AI_ENTER. Never teleport-board.
            if matches!(member.ai_state(), AIState::Entering) {
                continue;
            }
            self.assault_transport_ai_enter(mid, crawler_id);
        }
    }

    /// C++ `ai->aiExit(transport, CMD_FROM_AI)` — ExitStart/End walk.
    fn assault_transport_ai_exit_with_effects(
        &mut self,
        member_id: ObjectId,
        crawler_id: ObjectId,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) {
        use crate::game_logic::host_command_button_hunt::HUNT_CMD_FROM_AI;

        if let Some(c) = self.objects.get_mut(&crawler_id) {
            c.remove_occupant_with_partition_owner(
                member_id,
                &mut self.events.ownership_events,
                &mut self.partition_manager,
            );
        }
        let _ =
            self.unit_command_exit_via_open_contain_with_effects(member_id, crawler_id, effects);
        if let Some(unit) = self.objects.get_mut(&member_id) {
            unit.orders.last_command_source = HUNT_CMD_FROM_AI;
        }
    }

    /// C++ `ai->aiEnter(transport, CMD_FROM_AI)` — walk to hull, board on arrival.
    fn assault_transport_ai_enter(&mut self, member_id: ObjectId, crawler_id: ObjectId) {
        use crate::game_logic::host_command_button_hunt::HUNT_CMD_FROM_AI;

        let crawler_pos = self.objects.get(&crawler_id).map(|c| c.get_position());
        if let Some(unit) = self.objects.get_mut(&member_id) {
            unit.set_order_target_with_operation(
                Some(crawler_id),
                &mut self.events.attack_events,
                &mut crate::game_logic::ObjectAudio::queue(&mut self.queued_audio_events),
                self.timing.frame,
                &mut crate::game_logic::ScriptPresentationEffects::default()
                    .reborrow_for_world(&mut self.partition_manager, &self.host_trigger_world, &self.team_factory),
            );
            unit.motion.blocking.ignored_obstacle_id = Some(crawler_id);
            unit.orders.last_command_source = HUNT_CMD_FROM_AI;
        }
        if let Some(pos) = crawler_pos {
            self.path_approach_with_state_ignoring(
                member_id,
                pos,
                AIState::Entering,
                Some(crawler_id),
            );
        } else if let Some(unit) = self.objects.get_mut(&member_id) {
            unit.set_ai_state(
                AIState::Entering,
                self.timing.frame,
                &mut crate::game_logic::ObjectAudio::queue(&mut self.queued_audio_events),
            );
            unit.motion.blocking.ignored_obstacle_id = Some(crawler_id);
        }
    }

    fn assault_transport_prune_members(&mut self, crawler_id: ObjectId) {
        use crate::game_logic::host_command_button_hunt::HUNT_CMD_FROM_AI;

        let members = {
            let Some(c) = self.objects.get(&crawler_id) else {
                return;
            };
            let Some(a) = c.transit.passengers.assault_transport.as_ref() else {
                return;
            };
            a.member_ids.clone()
        };
        let mut drop: Vec<usize> = Vec::new();
        for (i, mid_raw) in members.iter().copied().enumerate() {
            let mid = ObjectId(mid_raw);
            let Some(member) = self.objects.get(&mid) else {
                drop.push(i);
                continue;
            };
            if !member.is_alive() || member.orders.last_command_source != HUNT_CMD_FROM_AI {
                drop.push(i);
            }
        }
        if drop.is_empty() {
            return;
        }
        if let Some(c) = self.objects.get_mut(&crawler_id) {
            if let Some(a) = c.transit.passengers.assault_transport.as_mut() {
                for i in drop.into_iter().rev() {
                    a.remove_member_at(i);
                }
            }
        }
    }

    fn assault_transport_add_new_members(&mut self, crawler_id: ObjectId) {
        use crate::game_logic::host_troop_crawler::is_assault_member_wounded;

        let occupants = {
            let Some(c) = self.objects.get(&crawler_id) else {
                return;
            };
            c.transit.occupants.clone()
        };
        for occ in occupants {
            let wounded = self
                .objects
                .get(&occ)
                .map(|u| is_assault_member_wounded(u.active_body_ledger.health.current, u.active_body_ledger.health.maximum))
                .unwrap_or(false);
            if let Some(c) = self.objects.get_mut(&crawler_id) {
                if let Some(a) = c.transit.passengers.assault_transport.as_mut() {
                    let _ = a.try_add_member(occ.0, wounded);
                }
            }
        }
        if let Some(c) = self.objects.get_mut(&crawler_id) {
            if let Some(a) = c.transit.passengers.assault_transport.as_mut() {
                a.new_occupants_are_new_members = true;
            }
        }
    }

    fn assault_transport_is_attack_pointless(&self, crawler_id: ObjectId) -> bool {
        let Some(c) = self.objects.get(&crawler_id) else {
            return false;
        };
        if !matches!(c.ai_state(), AIState::Attacking) && !c.status.attacking {
            return false;
        }
        let Some(a) = c.transit.passengers.assault_transport.as_ref() else {
            return false;
        };
        if a.member_ids.is_empty() {
            return false;
        }
        // C++: attacking + every member is new → idle.
        (0..a.member_ids.len()).all(|i| a.is_new_member(i))
    }
}
