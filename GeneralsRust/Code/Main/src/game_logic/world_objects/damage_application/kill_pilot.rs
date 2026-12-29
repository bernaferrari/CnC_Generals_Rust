//! `ActiveBody.cpp:386–413` `DAMAGE_KILL_PILOT` continuation: stationary
//! `RiderChange` evacuation, vehicle unmanning, transition FX, and body finish.
use super::*;
use crate::game_logic::object::{DamageApplication, KillPilotAction};

impl GameLogic {
    /// Complete a paused `KillPilot` continuation on the receiving owner.
    /// Returns `Ok(false)` when a reentrant callback retires or replaces the
    /// victim incarnation so the outer damage pipeline must stop cleanly.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn resolve_kill_pilot_continuation(
        &mut self,
        victim_id: ObjectId,
        application: &mut DamageApplication,
        frame: u32,
        callback_player: Option<u32>,
        source_players: &[Option<(ObjectId, u32)>; 2],
        #[cfg(feature = "game_client")] begin_secondaries: &[Option<generals_presentation::fx::HostFxObjectPose>;
             2],
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<bool> {
        let Some(continuation) = application.take_kill_pilot() else {
            return Ok(true);
        };
        if continuation.action == KillPilotAction::StationaryRiderChange {
            if !self.evacuate_stationary_rider_change(victim_id, continuation.source, effects)? {
                return Ok(false);
            }
        } else if continuation.action == KillPilotAction::Unman
            && !self.unman_kill_pilot_victim(victim_id, effects)?
        {
            return Ok(false);
        }
        if let Some(transition) = continuation.transition.as_ref() {
            let Some(victim) = self.objects.get(&victim_id) else {
                return Ok(false);
            };
            let rider_identity = self.live_draw_playback_identity(victim);
            self.execute_receiving_transition_damage_fx(
                victim_id,
                &rider_identity,
                transition.clone(),
                continuation.source_fx.as_ref(),
                self.timing.frame,
                callback_player,
                effects,
            )?;
            if !self.victim_matches_identity(victim_id, &rider_identity) {
                return Ok(false);
            }
        }

        #[cfg(feature = "game_client")]
        {
            let environment = self.observe_object_fx_environment_for(victim_id);
            Self::with_object_fx_services(
                &mut self.view.session_view,
                &mut self.queued_audio_events,
                callback_player,
                self.services.world_services.shroud(),
                effects,
                &environment,
                self.services.world_services.terrain(),
                &self.pathfinding_system.grid,
                &self.timing.logic_random,
                |view| {
                    let players = &mut self.roster.players;
                    let Some(victim) = self.objects.get_mut(&victim_id) else {
                        return;
                    };
                    victim.finish_kill_pilot_after_transition(
                        &continuation,
                        &mut self.feedback.health_events,
                        |effect| {
                            Self::apply_body_player_effect(players, frame, source_players, effect)
                        },
                        &mut |object, effect, source| {
                            let (source, secondary) = resolve_armor_or_body_fx_secondary(
                                &effect,
                                object.condition.damage.last_damage_source,
                                source,
                                continuation.source_fx.as_ref(),
                                begin_secondaries,
                            );
                            Self::execute_body_state_fx_with_view(
                                object,
                                effect,
                                source,
                                secondary,
                                callback_player,
                                self.services.world_services.shroud(),
                                &mut self.weapons.combat_particles,
                                frame,
                                &self.rules.combat_rules.damage_fx_definitions,
                                view,
                            );
                        },
                    );
                },
            );
        }
        #[cfg(not(feature = "game_client"))]
        {
            let body_particle_source = callback_player
                .and_then(|player| self.current_native_slave_source(victim_id, player).ok());
            let mut body_particles = headless_body_particle_update(
                body_particle_source,
                effects.pristine_bones,
                &mut self.combat_particles,
                &mut self.session_view.client_random,
                callback_player,
                &self.world_services,
                frame,
            );
            let players = &mut self.players;
            if let Some(victim) = self.objects.get_mut(&victim_id) {
                victim.finish_kill_pilot_after_transition(
                    &continuation,
                    &mut self.health_events,
                    |effect| Self::apply_body_player_effect(players, frame, source_players, effect),
                    &mut |object, effect, source| {
                        Self::execute_body_state_fx_without_view_with_particles(
                            object,
                            effect,
                            source,
                            &mut self.queued_audio_events,
                            &self.logic_random,
                            &self.damage_fx_definitions,
                            &mut body_particles,
                        )
                    },
                );
            }
        }
        Ok(true)
    }

    /// C++ ActiveBody.cpp:386-397: stationary RiderChange bike evacuates
    /// instantly (which scuttles the bike), then damager->scoreTheKill(rider)
    /// and rider->kill().
    fn evacuate_stationary_rider_change(
        &mut self,
        victim_id: ObjectId,
        damager_source: Option<ObjectId>,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<bool> {
        let Some((birth, riders)) = self.objects.get(&victim_id).map(|victim| {
            (
                std::sync::Arc::downgrade(&victim.display.visual_draw_identity_token),
                victim.contained_unit_ids().to_vec(),
            )
        }) else {
            return Ok(false);
        };
        let first_rider = riders.first().copied();
        for rider_id in &riders {
            if !self.rider_change_remove_occupant_with_effects(victim_id, *rider_id, effects) {
                if let Some(victim) = self.objects.get_mut(&victim_id) {
                    victim.remove_occupant_with_partition_owner(
                        *rider_id,
                        &mut self.events.ownership_events,
                        &mut self.partition_manager,
                    );
                    victim.rider_change.mark_scuttled(self.timing.frame);
                }
                if let Some(rider) = self.objects.get_mut(rider_id) {
                    rider.finish_containment_reference_with_partition_owner(
                        None,
                        true,
                        &mut self.partition_manager,
                    );
                }
            }
        }
        if riders.is_empty()
            && let Some(victim) = self.objects.get_mut(&victim_id)
        {
            victim.rider_change.mark_scuttled(self.timing.frame);
        }
        if let Some(rider_id) = first_rider {
            if let Some(damager_id) = damager_source
                && self.objects.contains_key(&damager_id)
                && self.objects.contains_key(&rider_id)
            {
                self.score_the_kill_experience_with_effects_and_interpreter(
                    damager_id, rider_id, None, effects,
                )?;
            }
            if self.objects.contains_key(&rider_id) {
                self.apply_owned_kill_with_effects(
                    rider_id,
                    crate::game_logic::combat::DamageType::Unresistable,
                    crate::game_logic::host_usa_pilot::HostDeathType::Normal,
                    effects,
                )?;
            }
        }
        Ok(self.object_birth_matches(victim_id, &birth))
    }

    /// ActiveBody.cpp:400-413. Disable runs its power, radar and car-bomb
    /// callbacks before deselection, virtual Idle and Team transfer.
    fn unman_kill_pilot_victim(
        &mut self,
        victim_id: ObjectId,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<bool> {
        let Some(victim) = self.objects.get_mut(&victim_id) else {
            return Ok(false);
        };
        let birth = std::sync::Arc::downgrade(&victim.display.visual_draw_identity_token);
        if !victim.is_unmanned() {
            victim.status.unmanned_owner_team = Some(victim.team);
            victim.status.unmanned_owner_player_id = victim.owner_player_id;
        }
        self.set_owned_unmanned(victim_id, effects)?;
        if !self.object_birth_matches(victim_id, &birth) {
            return Ok(false);
        }
        self.deselect_drawable(victim_id);
        self.unit_command_ai_idle_owned_with_effects(victim_id, effects)?;
        if !self.object_birth_matches(victim_id, &birth) {
            return Ok(false);
        }
        self.transfer_unmanned_to_neutral_team(victim_id, effects)?;
        Ok(self.object_birth_matches(victim_id, &birth))
    }
}
