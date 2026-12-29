//! `game_client` / headless body-FX callback phases invoked by `body_pipeline`:
//! initial `begin_damage`, post-reaction state callbacks + transition FX yield,
//! and post-`onDie` `DamageFX` + finish with partition updates.
use super::*;
use crate::game_logic::object::DamageApplication;

impl GameLogic {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn begin_body_damage_phase(
        &mut self,
        victim_id: ObjectId,
        damage: f32,
        source_id: Option<ObjectId>,
        source_players: &[Option<(ObjectId, u32)>; 2],
        damage_type: crate::game_logic::combat::DamageType,
        death_type: crate::game_logic::host_usa_pilot::HostDeathType,
        fx_override: Option<crate::game_logic::combat::DamageType>,
        frame: u32,
        callback_player: Option<u32>,
        context: &DamageHitContext,
        #[cfg(feature = "game_client")] begin_armor_source: Option<
            &crate::game_logic::host_transition_damage_fx::HostDamageFxVictim,
        >,
        #[cfg(feature = "game_client")] begin_secondaries: &[Option<generals_presentation::fx::HostFxObjectPose>;
             2],
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> Option<DamageApplication> {
        #[cfg(feature = "game_client")]
        {
            let begin_player = callback_player;
            let native_body = {
                let victim = self.objects.get(&victim_id)?;
                let source = victim.owner_player_id.map(|id| id as i32).unwrap_or(-1);
                (
                    self.live_draw_playback_identity(victim),
                    self.is_loading_map(),
                    self.native_lighting_time_of_day(),
                    self.receiving_audio_locality_for_player(source),
                )
            };
            let fx_operation_environment = self.observe_object_fx_environment_for(victim_id);
            Some(Self::with_object_fx_services(
                &mut self.view.session_view,
                &mut self.queued_audio_events,
                begin_player,
                self.services.world_services.shroud(),
                effects,
                &fx_operation_environment,
                self.services.world_services.terrain(),
                &self.pathfinding_system.grid,
                &self.timing.logic_random,
                |view| {
                    let victim = self
                        .objects
                        .get_mut(&victim_id)
                        .expect("validated receiving victim");
                    let players = &mut self.roster.players;
                    victim.begin_damage_with_context_and_effects_with_operation(
                        damage,
                        source_id,
                        damage_type,
                        death_type,
                        fx_override,
                        frame,
                        context,
                        &mut self.feedback.health_events,
                        Some(&mut self.events.ownership_events),
                        |effect| {
                            Self::apply_body_player_effect(players, frame, source_players, effect)
                        },
                        &mut |object, effect, source| {
                            if let crate::game_logic::object::BodyStateFx::NativeVisualState(
                                state,
                            ) = &effect
                            {
                                if let Some(native_view) = view.effects.view.as_mut() {
                                    let mut change = crate::game_logic::NativeBodyVisualChange {
                                        audio_policy: view.audio.policy().clone(),
                                        identity: native_body.0.clone(),
                                        state: generals_sim::object::BodyDamageType::Pristine,
                                        loading_map: native_body.1,
                                        time_of_day: native_body.2,
                                        locality: native_body.3,
                                    };
                                    let audio = view
                                        .effects
                                        .audio
                                        .as_mut()
                                        .and_then(|audio| audio.native_ambient());
                                    change.deliver(*state, &mut **native_view, audio);
                                }
                                // ActiveBody::evaluateVisualCondition updates its
                                // native drawable first, then synchronously replaces
                                // body auto-particles before entering later callbacks.
                                view.update_body_auto_particles(
                                    &mut self.weapons.combat_particles,
                                    object,
                                    *state,
                                    frame,
                                );
                                return;
                            }
                            let (source, secondary) = resolve_armor_or_body_fx_secondary(
                                &effect,
                                object.condition.damage.last_damage_source,
                                source,
                                begin_armor_source,
                                begin_secondaries,
                            );
                            Self::execute_body_state_fx_with_view(
                                object,
                                effect,
                                source,
                                secondary,
                                begin_player,
                                self.services.world_services.shroud(),
                                &mut self.weapons.combat_particles,
                                frame,
                                &self.rules.combat_rules.damage_fx_definitions,
                                view,
                            );
                        },
                        self.timing.frame,
                        &mut crate::game_logic::ScriptPresentationEffects::default()
                            .reborrow_for_world(
                                &mut self.partition_manager,
                                &self.host_trigger_world,
                                &self.team_factory,
                            ),
                        true,
                        Some(&self.timing.logic_random),
                    )
                },
            ))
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
                self.frame,
            );
            let players = &mut self.players;
            let victim = self.objects.get_mut(&victim_id)?;
            Some(victim.begin_damage_with_context_and_effects_with_operation(
                damage,
                source_id,
                damage_type,
                death_type,
                fx_override,
                frame,
                context,
                &mut self.health_events,
                Some(&mut self.ownership_events),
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
                self.frame,
                &mut crate::game_logic::ScriptPresentationEffects::default().reborrow_for_world(
                    &mut self.partition_manager,
                    &self.host_trigger_world,
                    &self.team_factory,
                ),
                true,
                Some(&self.logic_random),
            ))
        }
    }

    pub(super) fn complete_body_state_callbacks_phase(
        &mut self,
        victim_id: ObjectId,
        victim_identity: &crate::assets::LiveDrawPlaybackIdentity,
        application: &mut DamageApplication,
        callback_source: Option<&crate::game_logic::host_transition_damage_fx::HostDamageFxVictim>,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<Option<bool>> {
        let mut transition_callback_ran = false;
        #[cfg(feature = "game_client")]
        {
            let callback_player = self.local_player_id();
            let callback_secondary = self.observe_fx_list_die_secondary(victim_id);
            let fx_operation_environment = self.observe_object_fx_environment_for(victim_id);
            let mut transition_yield = None;
            Self::with_object_fx_services(
                &mut self.view.session_view,
                &mut self.queued_audio_events,
                callback_player,
                self.services.world_services.shroud(),
                effects,
                &fx_operation_environment,
                self.services.world_services.terrain(),
                &self.pathfinding_system.grid,
                &self.timing.logic_random,
                |view| {
                    if let Some(victim) = self.objects.get_mut(&victim_id) {
                        transition_yield = application
                            .complete_body_state_callbacks_yield_transition(
                                victim,
                                callback_source,
                                &self.timing.logic_random,
                                &mut |object, effect, source| {
                                    Self::execute_body_state_fx_with_view(
                                        object,
                                        effect,
                                        source,
                                        callback_secondary.as_ref(),
                                        callback_player,
                                        self.services.world_services.shroud(),
                                        &mut self.weapons.combat_particles,
                                        self.timing.frame,
                                        &self.rules.combat_rules.damage_fx_definitions,
                                        view,
                                    );
                                },
                            );
                    }
                },
            );
            if let Some(event) = transition_yield.take() {
                transition_callback_ran = true;
                self.execute_receiving_transition_damage_fx(
                    victim_id,
                    victim_identity,
                    event,
                    callback_source,
                    self.timing.frame,
                    callback_player,
                    effects,
                )?;
                if !self.victim_matches_identity(victim_id, victim_identity) {
                    return Ok(None);
                }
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
                        if let Some(victim) = self.objects.get_mut(&victim_id) {
                            application.finish_body_state_callbacks_after_transition(
                                victim,
                                callback_source,
                                &self.timing.logic_random,
                                &mut |object, effect, source| {
                                    Self::execute_body_state_fx_with_view(
                                        object,
                                        effect,
                                        source,
                                        callback_secondary.as_ref(),
                                        callback_player,
                                        self.services.world_services.shroud(),
                                        &mut self.weapons.combat_particles,
                                        self.timing.frame,
                                        &self.rules.combat_rules.damage_fx_definitions,
                                        view,
                                    );
                                },
                            );
                        }
                    },
                );
            }
        }
        #[cfg(not(feature = "game_client"))]
        {
            let mut transition_yield = None;
            let body_particle_player = self.local_player_id();
            {
                let body_particle_source = body_particle_player
                    .and_then(|player| self.current_native_slave_source(victim_id, player).ok());
                let mut body_particles = headless_body_particle_update(
                    body_particle_source,
                    effects.pristine_bones,
                    &mut self.combat_particles,
                    &mut self.session_view.client_random,
                    body_particle_player,
                    &self.world_services,
                    self.frame,
                );
                if let Some(victim) = self.objects.get_mut(&victim_id) {
                    transition_yield = application.complete_body_state_callbacks_yield_transition(
                        victim,
                        callback_source,
                        &self.logic_random,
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
            if let Some(event) = transition_yield.take() {
                transition_callback_ran = true;
                self.execute_receiving_transition_damage_fx(
                    victim_id,
                    victim_identity,
                    event,
                    callback_source,
                    self.frame,
                    body_particle_player,
                    effects,
                )?;
                if !self.victim_matches_identity(victim_id, victim_identity) {
                    return Ok(None);
                }
                let body_particle_player = self.local_player_id();
                let body_particle_source = body_particle_player
                    .and_then(|player| self.current_native_slave_source(victim_id, player).ok());
                let mut body_particles = headless_body_particle_update(
                    body_particle_source,
                    effects.pristine_bones,
                    &mut self.combat_particles,
                    &mut self.session_view.client_random,
                    body_particle_player,
                    &self.world_services,
                    self.frame,
                );
                if let Some(victim) = self.objects.get_mut(&victim_id) {
                    application.finish_body_state_callbacks_after_transition(
                        victim,
                        callback_source,
                        &self.logic_random,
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
        }
        Ok(Some(transition_callback_ran))
    }

    pub(super) fn dispatch_damage_fx_and_finish_phase(
        &mut self,
        victim_id: ObjectId,
        application: DamageApplication,
        source: Option<&crate::game_logic::host_transition_damage_fx::HostDamageFxVictim>,
        mut after_damage_fx: Option<impl FnOnce(&mut Self, ObjectId)>,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> bool {
        // A tracer depicts travel. The victim owns the impact sound,
        // damage effects and throttle clock, including hits from shells
        // whose damage class happens to be SMALL_ARMS.
        #[cfg(feature = "game_client")]
        let after_fx = {
            let armor_player = self.local_player_id();
            let armor_secondary = application
                .source_id()
                .and_then(|id| self.objects.get(&id))
                .map(|object| {
                    Self::observe_host_fx_object(object, armor_player, self.services.world_services.shroud())
                });
            let fx_operation_environment = self.observe_object_fx_environment_for(victim_id);
            Self::with_object_fx_services(
                &mut self.view.session_view,
                &mut self.queued_audio_events,
                armor_player,
                self.services.world_services.shroud(),
                effects,
                &fx_operation_environment,
                self.services.world_services.terrain(),
                &self.pathfinding_system.grid,
                &self.timing.logic_random,
                |view| {
                    let victim = self
                        .objects
                        .get_mut(&victim_id)
                        .expect("damage victim remains installed until destroy-list cleanup");
                    application.dispatch_damage_fx_with_body_fx(
                        victim,
                        source,
                        &mut |object, effect, source| {
                            Self::execute_body_state_fx_with_view(
                                object,
                                effect,
                                source,
                                armor_secondary.as_ref(),
                                armor_player,
                                self.services.world_services.shroud(),
                                &mut self.weapons.combat_particles,
                                self.timing.frame,
                                &self.rules.combat_rules.damage_fx_definitions,
                                view,
                            )
                        },
                    )
                },
            )
        };
        #[cfg(not(feature = "game_client"))]
        let after_fx = {
            let body_particle_player = self.local_player_id();
            let body_particle_source = body_particle_player
                .and_then(|player| self.current_native_slave_source(victim_id, player).ok());
            let mut body_particles = headless_body_particle_update(
                body_particle_source,
                effects.pristine_bones,
                &mut self.combat_particles,
                &mut self.session_view.client_random,
                body_particle_player,
                &self.world_services,
                self.frame,
            );
            let victim = self
                .objects
                .get_mut(&victim_id)
                .expect("damage victim remains installed until destroy-list cleanup");
            application.dispatch_damage_fx_with_body_fx(
                victim,
                source,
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
            )
        };
        self.admit_object_drawable_deselection(victim_id);
        self.admit_host_radar_disabled_edges(victim_id);
        if after_fx.had_active_body() {
            after_damage_fx
                .take()
                .expect("non-forwarded damage retains its FX continuation")(
                self, victim_id
            );
        }
        let enable_repulsors = self.rules.enable_repulsors;
        #[cfg(feature = "game_client")]
        let destroyed = {
            let finish_secondary = self.observe_fx_list_die_secondary(victim_id);
            let finish_player = self.local_player_id();
            let fx_operation_environment = self.observe_object_fx_environment_for(victim_id);
            Self::with_object_fx_services(
                &mut self.view.session_view,
                &mut self.queued_audio_events,
                finish_player,
                self.services.world_services.shroud(),
                effects,
                &fx_operation_environment,
                self.services.world_services.terrain(),
                &self.pathfinding_system.grid,
                &self.timing.logic_random,
                |view| {
                    let victim = self
                        .objects
                        .get_mut(&victim_id)
                        .expect("post-FX victim remains installed until destroy-list cleanup");
                    after_fx.finish_with_body_fx_and_partition(
                        victim,
                        source,
                        enable_repulsors,
                        &mut |object, effect, source| {
                            Self::execute_body_state_fx_with_view(
                                object,
                                effect,
                                source,
                                finish_secondary.as_ref(),
                                finish_player,
                                self.services.world_services.shroud(),
                                &mut self.weapons.combat_particles,
                                self.timing.frame,
                                &self.rules.combat_rules.damage_fx_definitions,
                                view,
                            )
                        },
                        self.timing.frame,
                        &mut self.partition_manager,
                        Some(&self.timing.logic_random),
                    )
                },
            )
        };
        #[cfg(not(feature = "game_client"))]
        let destroyed = {
            let body_particle_player = self.local_player_id();
            let body_particle_source = body_particle_player
                .and_then(|player| self.current_native_slave_source(victim_id, player).ok());
            let mut body_particles = headless_body_particle_update(
                body_particle_source,
                effects.pristine_bones,
                &mut self.combat_particles,
                &mut self.session_view.client_random,
                body_particle_player,
                &self.world_services,
                self.frame,
            );
            let victim = self
                .objects
                .get_mut(&victim_id)
                .expect("post-FX victim remains installed until destroy-list cleanup");
            after_fx.finish_with_body_fx_and_partition(
                victim,
                source,
                enable_repulsors,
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
                self.frame,
                &mut self.partition_manager,
                Some(&self.logic_random),
            )
        };
        self.admit_object_drawable_deselection(victim_id);
        self.admit_host_radar_disabled_edges(victim_id);
        destroyed
    }
}
