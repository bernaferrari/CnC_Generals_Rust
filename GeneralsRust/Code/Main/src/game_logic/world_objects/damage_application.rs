//! C++ ActiveBody.cpp:646–653: score, onDie, fresh source lookup, DamageFX.
//! This owner keeps both objects installed and finishes before the next hit.
use super::super::*;
use crate::game_logic::special_power_strikes::HostSpecialPowerStrikeRegistryMainExt;
use crate::game_logic::object::{DamageApplication, DamageHitContext, KillPilotAction};
#[path = "damage_callbacks.rs"]
mod damage_callbacks;
#[cfg(test)]
#[path = "owned_shock_damage_tests.rs"]
mod owned_shock_damage_tests;

/// Retarget observations taken after body callbacks, before world onDie.
#[derive(Debug)]
pub(crate) struct OwnedDamageResult {
    pub(in crate::game_logic) destroyed: bool,
    /// HP delta for this impact, before world callbacks can damage/heal again.
    pub(in crate::game_logic) hp_lost: f32,
    /// C++ `damageInfo->out.m_actualDamageDealt`, including non-HP handled branches
    /// (`KillPilot`, `KillGarrisoned`, `Status`, `Subdual`) and unclipped damage.
    pub(in crate::game_logic) actual_damage_dealt: f32,
    pub(in crate::game_logic) victim_position: glam::Vec3,
    pub(in crate::game_logic) victim_team: Team,
}

impl OwnedDamageResult {
    pub(crate) fn destroyed(&self) -> bool {
        self.destroyed
    }
}

#[derive(Clone, Copy)]
enum RetiredProjectileActor {
    Destroy,
    KeepAfterDeath,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ReceivingProjectileResolution {
    /// Empty/NONE or a name absent from the receiving ThingFactory catalog:
    /// Weapon.cpp:397-405 leaves m_projectileTmpl null and the ordinary
    /// projectileless branch runs.
    Projectileless,
    /// The first ProjectileUpdateInterface family is one this host materializes.
    Flight,
    /// The object template exists, but no behavior module supplies a
    /// ProjectileUpdateInterface; Weapon.cpp:1137-1142 places it at the target.
    PlaceAtDestination,
    /// The first C++ ProjectileUpdateInterface family has no receiving flight
    /// implementation here. This must fail closed instead of becoming a
    /// projectileless shot.
    Unsupported(crate::game_logic::projectile_definitions::ProjectileUpdateFamily),
}

impl GameLogic {
    /// Actual Body::setMaxHealth: no attemptHealing or damage callback walk.
    pub(in crate::game_logic) fn set_owned_body_max_health_with_effects(
        &mut self,
        id: ObjectId,
        maximum: f32,
        mode: crate::game_logic::object::MaxHealthChange,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> Option<()> {
        #[cfg(feature = "game_client")]
        let mut change = {
            let object = self.objects.get(&id)?;
            let player = object.owner_player_id.map(|id| id as i32).unwrap_or(-1);
            crate::game_logic::NativeBodyVisualChange {
                audio_policy: self.queued_audio_events.policy().clone(),
                identity: self.live_draw_playback_identity(object),
                state: generals_sim::object::BodyDamageType::Pristine,
                loading_map: self.is_loading_map(),
                time_of_day: self.native_lighting_time_of_day(),
                locality: self.receiving_audio_locality_for_player(player),
            }
        };
        let player = self.local_player_id();
        let bone_source =
            player.and_then(|player| self.current_native_slave_source(id, player).ok());
        let frame = self.frame;
        let shroud = self.world_services.shroud();
        let particles = &mut self.combat_particles;
        let random = &mut self.session_view.client_random;
        let object = self.objects.get_mut(&id)?;
        object.set_body_max_health_with_mode_and_body_fx(
            maximum,
            mode,
            &mut |object, effect, _source| match effect {
                crate::game_logic::object::BodyStateFx::NativeVisualState(state) => {
                    #[cfg(feature = "game_client")]
                    if let Some(view) = effects.view.as_mut() {
                        let audio = effects
                            .audio
                            .as_mut()
                            .and_then(|audio| audio.native_ambient());
                        change.deliver(state, &mut **view, audio);
                    }
                    crate::game_logic::body_particle_runtime::update_body_auto_particles(
                        particles,
                        object,
                        state,
                        frame,
                        player,
                        shroud,
                        effects,
                        random,
                        bone_source.as_ref(),
                    );
                }
                crate::game_logic::object::BodyStateFx::BodyParticleState => {
                    crate::game_logic::body_particle_runtime::update_body_auto_particles(
                        particles,
                        object,
                        object.body_damage_state,
                        frame,
                        player,
                        shroud,
                        effects,
                        random,
                        bone_source.as_ref(),
                    );
                }
                _ => {}
            },
        );
        Some(())
    }

    pub(in crate::game_logic) fn record_neutral_vehicle_sniped(
        players: &mut game_engine::common::fast_hash::FxHashMap<u32, crate::game_logic::Player>,
    ) {
        let neutral = players
            .iter()
            .filter_map(|(id, player)| player.is_reserved_neutral().then_some(*id))
            .min();
        if let Some(player) = neutral.and_then(|id| players.get_mut(&id)) {
            player.academy_stats.record_vehicle_sniped();
        }
    }

    pub(in crate::game_logic) fn apply_body_player_effect(
        players: &mut game_engine::common::fast_hash::FxHashMap<u32, crate::game_logic::Player>,
        frame: u32,
        source_players: &[Option<(ObjectId, u32)>],
        effect: crate::game_logic::object::BodyPlayerEffect,
    ) {
        match effect {
            crate::game_logic::object::BodyPlayerEffect::AttackedBy {
                victim_player,
                selected_source,
            } => Self::notify_residual_attacked_by(
                players,
                frame,
                source_players,
                victim_player,
                selected_source,
            ),
            crate::game_logic::object::BodyPlayerEffect::NeutralVehicleSniped => {
                Self::record_neutral_vehicle_sniped(players)
            }
        }
    }

    /// Shared bounded Body callback; source observations belong to this owner
    /// and are captured before its non-reentrant body mutation.
    pub(in crate::game_logic) fn notify_residual_attacked_by(
        players: &mut game_engine::common::fast_hash::FxHashMap<u32, crate::game_logic::Player>,
        frame: u32,
        source_players: &[Option<(ObjectId, u32)>],
        victim_player: Option<u32>,
        selected_source: Option<ObjectId>,
    ) {
        let Some(victim_player) = victim_player else {
            return;
        };
        let Some(attacker) = selected_source.and_then(|source| {
            source_players
                .iter()
                .flatten()
                .find(|(id, _)| *id == source)
                .map(|(_, player)| *player)
        }) else {
            return;
        };
        if let Some(player) = players.get_mut(&victim_player) {
            player.set_attacked_by_at(attacker as i32, frame);
        }
    }

    /// Weapon.cpp:1351/1470 excludes airborne victims, then completes each
    /// attemptDamage (including onDie) before advancing the victim iterator.
    pub(in crate::game_logic) fn apply_owned_radiation_field_tick(
        &mut self,
        victim_id: ObjectId,
        amount: f32,
        source_id: ObjectId,
        source_team: Team,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<Option<bool>> {
        let Some(victim) = self.objects.get(&victim_id) else { return Ok(None) };
        if !victim.is_alive() {
            return Ok(None);
        }
        if victim.is_significantly_above_terrain() {
            return Ok(Some(false));
        }
        self.apply_owned_damage_with_killer_team_with_effects(
            victim_id,
            amount,
            Some(source_id),
            crate::game_logic::combat::DamageType::Radiation,
            crate::game_logic::host_usa_pilot::HostDeathType::Normal,
            None,
            &DamageHitContext::default(),
            Some(source_team),
            effects,
        )
        .map(|result| result.map(|result| result.destroyed()))
    }

    /// Complete residual Body, Player and world callbacks on this receiving
    /// session before the caller resumes its candidate loop.
    pub(in crate::game_logic) fn apply_residual_damage_owned(
        &mut self,
        victim_id: ObjectId,
        amount: f32,
        source_id: Option<ObjectId>,
        damage_type: crate::game_logic::combat::DamageType,
        death_type: crate::game_logic::host_usa_pilot::HostDeathType,
        fx_override: Option<crate::game_logic::combat::DamageType>,
    ) -> generals_sim::GameLogicResult<bool> {
        self.apply_residual_damage_owned_with_effects(
            victim_id,
            amount,
            source_id,
            damage_type,
            death_type,
            fx_override,
            &mut Default::default(),
        )
    }

    pub(in crate::game_logic) fn apply_residual_damage_owned_with_effects(
        &mut self,
        victim_id: ObjectId,
        amount: f32,
        source_id: Option<ObjectId>,
        damage_type: crate::game_logic::combat::DamageType,
        death_type: crate::game_logic::host_usa_pilot::HostDeathType,
        fx_override: Option<crate::game_logic::combat::DamageType>,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<bool> {
        // Residual weapons and world effects use the same installed Body owner
        // as ordinary impacts. Finish reentrant bridge, score and onDie callbacks
        // before returning to the caller's original next-candidate boundary.
        Ok(self.apply_owned_damage_with_effects(
            victim_id,
            amount,
            source_id,
            damage_type,
            death_type,
            fx_override,
            &DamageHitContext::default(),
            effects,
        )?
        .is_some_and(|result| result.destroyed))
    }

    /// CPP Object1930–1940: preserve the requested damage/death types and
    /// invalid source, with the kill bit carried by this owned impact context.
    pub(in crate::game_logic) fn apply_owned_kill(
        &mut self,
        victim_id: ObjectId,
        damage_type: crate::game_logic::combat::DamageType,
        death_type: crate::game_logic::host_usa_pilot::HostDeathType,
    ) -> generals_sim::GameLogicResult<Option<OwnedDamageResult>> {
        self.apply_owned_kill_with_effects(
            victim_id,
            damage_type,
            death_type,
            &mut Default::default(),
        )
    }

    pub(in crate::game_logic) fn apply_owned_kill_with_effects(
        &mut self,
        victim_id: ObjectId,
        damage_type: crate::game_logic::combat::DamageType,
        death_type: crate::game_logic::host_usa_pilot::HostDeathType,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<Option<OwnedDamageResult>> {
        let Some(victim) = self.objects.get(&victim_id) else { return Ok(None) };
        let amount = if victim.thing().template.body_kind.is_some() {
            // CPP Object::kill takes the actual receiving Body max health,
            // including zero for InactiveBody; the kill bit is independent.
            victim.health.maximum
        } else if victim.health.maximum > 0.0 {
            victim.health.maximum
        } else {
            victim.max_health.max(1.0)
        };
        self.apply_owned_damage_with_effects(
            victim_id,
            amount,
            None,
            damage_type,
            death_type,
            None,
            &DamageHitContext::for_kill(),
            effects,
        )
    }

    /// Admit one unapplied health operation through the receiving body's real
    /// synchronous callbacks. Completed receipts never enter this method.

    pub(crate) fn apply_owned_damage(
        &mut self,
        victim_id: ObjectId,
        damage: f32,
        source_id: Option<ObjectId>,
        damage_type: crate::game_logic::combat::DamageType,
        death_type: crate::game_logic::host_usa_pilot::HostDeathType,
        fx_override: Option<crate::game_logic::combat::DamageType>,
        context: &DamageHitContext,
    ) -> generals_sim::GameLogicResult<Option<OwnedDamageResult>> {
        self.apply_owned_damage_with_effects(
            victim_id,
            damage,
            source_id,
            damage_type,
            death_type,
            fx_override,
            context,
            &mut Default::default(),
        )
    }

    pub(crate) fn apply_owned_damage_with_effects(
        &mut self,
        victim_id: ObjectId,
        damage: f32,
        source_id: Option<ObjectId>,
        damage_type: crate::game_logic::combat::DamageType,
        death_type: crate::game_logic::host_usa_pilot::HostDeathType,
        fx_override: Option<crate::game_logic::combat::DamageType>,
        context: &DamageHitContext,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<Option<OwnedDamageResult>> {
        self.apply_owned_damage_with_killer_team_with_effects(
            victim_id,
            damage,
            source_id,
            damage_type,
            death_type,
            fx_override,
            context,
            None,
            effects,
        )
    }

    /// CPP Object::attemptHealing calls Body::attemptHealing directly. Keep
    /// repair admission distinct from weapons carrying DAMAGE_HEALING while
    /// sharing the receiving owner's synchronous Body/callback completion.
    pub(crate) fn apply_owned_healing(
        &mut self,
        victim_id: ObjectId,
        amount: f32,
        source_id: Option<ObjectId>,
    ) -> generals_sim::GameLogicResult<Option<OwnedDamageResult>> {
        self.apply_owned_healing_with_effects(victim_id, amount, source_id, &mut Default::default())
    }

    pub(crate) fn apply_owned_healing_with_effects(
        &mut self,
        victim_id: ObjectId,
        amount: f32,
        source_id: Option<ObjectId>,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<Option<OwnedDamageResult>> {
        let context = DamageHitContext::new(
            source_id.and_then(|id| self.objects.get(&id)),
            None,
            crate::game_logic::combat::DamageType::Healing,
        )
        .with_healing_entry();
        self.apply_owned_damage_with_effects(
            victim_id,
            amount,
            source_id,
            crate::game_logic::combat::DamageType::Healing,
            crate::game_logic::host_usa_pilot::HostDeathType::None,
            None,
            &context,
            effects,
        )
    }

    /// Callers that already capture a killer team preserve that provenance.
    /// Queued and moving impacts pass no override, retaining their live-source
    /// team lookup. Source identity still drives XP and the fresh DamageFX lookup.
    pub(in crate::game_logic) fn apply_owned_damage_with_killer_team(
        &mut self,
        victim_id: ObjectId,
        damage: f32,
        source_id: Option<ObjectId>,
        damage_type: crate::game_logic::combat::DamageType,
        death_type: crate::game_logic::host_usa_pilot::HostDeathType,
        fx_override: Option<crate::game_logic::combat::DamageType>,
        context: &DamageHitContext,
        killer_team_override: Option<Team>,
    ) -> generals_sim::GameLogicResult<Option<OwnedDamageResult>> {
        self.apply_owned_damage_with_killer_team_with_effects(
            victim_id,
            damage,
            source_id,
            damage_type,
            death_type,
            fx_override,
            context,
            killer_team_override,
            &mut Default::default(),
        )
    }

    pub(in crate::game_logic) fn apply_owned_damage_with_killer_team_with_effects(
        &mut self,
        victim_id: ObjectId,
        damage: f32,
        source_id: Option<ObjectId>,
        damage_type: crate::game_logic::combat::DamageType,
        death_type: crate::game_logic::host_usa_pilot::HostDeathType,
        fx_override: Option<crate::game_logic::combat::DamageType>,
        context: &DamageHitContext,
        killer_team_override: Option<Team>,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<Option<OwnedDamageResult>> {
        let was_unsubdued_projectile = damage_type.is_subdual()
            && self.objects.get(&victim_id).is_some_and(|victim| {
                victim.is_kind_of(crate::game_logic::KindOf::Projectile) && !victim.is_subdued()
            });
        let result = self.apply_owned_damage_with_killer_team_and_after_fx_with_effects(
            victim_id,
            damage,
            source_id,
            damage_type,
            death_type,
            fx_override,
            context,
            killer_team_override,
            |_, _| {},
            effects,
        )?;
        if was_unsubdued_projectile
            && self
                .objects
                .get(&victim_id)
                .is_some_and(|victim| victim.is_subdued())
        {
            self.jam_combat_projectile_after_subdual_edge(victim_id);
        }
        // C++ ActiveBody::attemptDamage DAMAGE_KILL_GARRISONED kills
        // floor(amount) occupants synchronously inside the damage call
        // (ActiveBody.cpp:421-460); the body only records the count.
        if matches!(
            damage_type,
            crate::game_logic::combat::DamageType::KillGarrisoned
        ) {
            let source_team = source_id
                .and_then(|id| self.objects.get(&id))
                .map_or(Team::Neutral, |source| source.team);
            self.flush_pending_kill_garrisoned_with_effects(
                victim_id,
                source_id,
                source_team,
                effects,
            )?;
        }
        Ok(result)
    }

    /// The observer runs at this same real synchronous DamageFX boundary;
    /// policy is then read from the driving world, never captured at ingress.
    pub(in crate::game_logic) fn apply_owned_damage_with_killer_team_and_after_fx(
        &mut self,
        victim_id: ObjectId,
        damage: f32,
        source_id: Option<ObjectId>,
        damage_type: crate::game_logic::combat::DamageType,
        death_type: crate::game_logic::host_usa_pilot::HostDeathType,
        fx_override: Option<crate::game_logic::combat::DamageType>,
        context: &DamageHitContext,
        killer_team_override: Option<Team>,
        after_damage_fx: impl FnOnce(&mut Self, ObjectId),
    ) -> generals_sim::GameLogicResult<Option<OwnedDamageResult>> {
        self.apply_owned_damage_with_killer_team_and_after_fx_with_effects(
            victim_id,
            damage,
            source_id,
            damage_type,
            death_type,
            fx_override,
            context,
            killer_team_override,
            after_damage_fx,
            &mut Default::default(),
        )
    }

    pub(in crate::game_logic) fn apply_owned_damage_with_killer_team_and_after_fx_with_effects(
        &mut self,
        victim_id: ObjectId,
        damage: f32,
        source_id: Option<ObjectId>,
        damage_type: crate::game_logic::combat::DamageType,
        death_type: crate::game_logic::host_usa_pilot::HostDeathType,
        fx_override: Option<crate::game_logic::combat::DamageType>,
        context: &DamageHitContext,
        killer_team_override: Option<Team>,
        after_damage_fx: impl FnOnce(&mut Self, ObjectId),
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<Option<OwnedDamageResult>> {
        let mut receiving_effects = effects.reborrow();
        if let Some(interpreter) = context.topple_interpreter() {
            receiving_effects.script_events =
                Some(interpreter);
        }
        let effects = &mut receiving_effects;

        // Before any reentrant world callback, ActiveBody can select either
        // this impact's source or its retained same/previous-frame source.
        // Resolve both from this receiving object store; the bounded body phase
        // cannot remove or transfer either source before its Player callback.
        let Some(previous_source) = self.objects.get(&victim_id).map(|victim| victim.last_damage_source) else { return Ok(None) };
        let source_players = [source_id, previous_source].map(|source| {
            source.and_then(|id| {
                self.objects
                    .get(&id)
                    .and_then(|object| object.owner_player_id.map(|player| (id, player)))
            })
        });
        let context = context
            .clone()
            .with_last_damage_sources(
                source_id.and_then(|id| self.objects.get(&id)),
                previous_source.and_then(|id| self.objects.get(&id)),
            )
            .with_neutral_player_id(
                self.players
                    .iter()
                    .filter_map(|(id, player)| player.is_reserved_neutral().then_some(*id))
                    .min(),
            );
        // C++ HiveStructureBody forwards the same DamageInfo synchronously to
        // the closest Object in SpawnBehavior::m_spawnIDs. Main owns that
        // relationship on the receiving parent; do the forwarding before the
        // parent enters ActiveBody so no virtual slot mirror can become a
        // second damage authority.
        let mut after_damage_fx = Some(after_damage_fx);
        if let Some(result) = self.try_owned_hive_structure_damage(
            victim_id,
            damage,
            source_id,
            damage_type,
            death_type,
            fx_override,
            killer_team_override,
            &mut after_damage_fx,
            &context,
            effects,
        )? {
            return Ok(Some(result));
        }
        let frame = self.frame;
        let Some(victim) = self.objects.get(&victim_id) else {
            return Ok(None);
        };
        let before_hp = victim.health.current;
        let can_subdue_active_producer = damage_type.is_subdual()
            && victim.producer_energy_on_disabled_edge().is_some()
            && !victim.has_disabled_type();
        let callback_player = self.local_player_id();
        #[cfg(feature = "game_client")]
        let begin_player = callback_player;
        #[cfg(feature = "game_client")]
        let begin_armor_source = source_id
            .and_then(|id| self.objects.get(&id))
            .map(crate::game_logic::host_transition_damage_fx::snapshot_damage_fx_source);
        #[cfg(feature = "game_client")]
        let begin_secondaries = [source_id, previous_source].map(|id| {
            id.and_then(|id| self.objects.get(&id)).map(|object| {
                Self::observe_host_fx_object(object, begin_player, self.world_services.shroud())
            })
        });
        #[cfg(feature = "game_client")]
        let native_body = {
            let Some(victim) = self.objects.get(&victim_id) else { return Ok(None) };
            let source = victim.owner_player_id.map(|id| id as i32).unwrap_or(-1);
            (
                self.live_draw_playback_identity(victim),
                self.is_loading_map(),
                self.native_lighting_time_of_day(),
                self.receiving_audio_locality_for_player(source),
            )
        };
        #[cfg(feature = "game_client")]
        let fx_operation_environment = self.observe_object_fx_environment_for(victim_id);
        #[cfg(feature = "game_client")]
        let mut application = Self::with_object_fx_services(
            &mut self.session_view,
            &mut self.queued_audio_events,
            begin_player,
            self.world_services.shroud(),
            effects,
            &fx_operation_environment,
            self.world_services.terrain(),
            &self.pathfinding_system.grid,
            &self.logic_random,
            |view| {
                let victim = self
                    .objects
                    .get_mut(&victim_id)
                    .expect("validated receiving victim");
                let players = &mut self.players;
                victim.begin_damage_with_context_and_effects_with_operation(
                    damage,
                    source_id,
                    damage_type,
                    death_type,
                    fx_override,
                    frame,
                    &context,
                    &mut self.health_events,
                    Some(&mut self.ownership_events),
                    |effect| {
                        Self::apply_body_player_effect(players, frame, &source_players, effect)
                    },
                    &mut |object, effect, source| {
                        if let crate::game_logic::object::BodyStateFx::NativeVisualState(state) =
                            &effect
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
                                &mut self.combat_particles,
                                object,
                                *state,
                                frame,
                            );
                            return;
                        }
                        let source = if matches!(
                            &effect,
                            crate::game_logic::object::BodyStateFx::ArmorDamage { .. }
                        ) {
                            begin_armor_source.as_ref()
                        } else {
                            source
                        };
                        let secondary_id = if matches!(
                            &effect,
                            crate::game_logic::object::BodyStateFx::ArmorDamage { .. }
                        ) {
                            source.map(|source| ObjectId(source.id))
                        } else {
                            object.last_damage_source
                        };
                        let secondary = begin_secondaries
                            .iter()
                            .flatten()
                            .find(|pose| Some(ObjectId(pose.id)) == secondary_id);
                        Self::execute_body_state_fx_with_view(
                            object,
                            effect,
                            source,
                            secondary,
                            begin_player,
                            self.world_services.shroud(),
                            &mut self.combat_particles,
                            frame,
                            &self.damage_fx_definitions,
                            view,
                        );
                    },
                    self.frame,
                    &mut crate::game_logic::ScriptPresentationEffects::default()
                        .reborrow_for_world(&mut self.partition_manager, &self.host_trigger_world, &self.team_factory),
                    true,
                    Some(&self.logic_random),
                )
            },
        );
        #[cfg(not(feature = "game_client"))]
        let mut application: DamageApplication = {
            let body_particle_player = callback_player;
            #[cfg(not(feature = "game_client"))]
            let mut body_particles =
                crate::game_logic::body_particle_runtime::HeadlessBodyParticleUpdate {
                    source: body_particle_player.and_then(|player| {
                        self.current_native_slave_source(victim_id, player).ok()
                    }),
                    pristine_bones: effects.pristine_bones,
                    particles: &mut self.combat_particles,
                    random: &mut self.session_view.client_random,
                    player: body_particle_player,
                    services: &self.world_services,
                    frame: self.frame,
                };
            let players = &mut self.players;
            let Some(victim) = self.objects.get_mut(&victim_id) else { return Ok(None) };
            victim.begin_damage_with_context_and_effects_with_operation(
                    damage,
                    source_id,
                    damage_type,
                    death_type,
                    fx_override,
                    frame,
                    &context,
                    &mut self.health_events,
                    Some(&mut self.ownership_events),
                    |effect| {
                        Self::apply_body_player_effect(players, frame, &source_players, effect)
                    },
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
                    &mut crate::game_logic::ScriptPresentationEffects::default()
                        .reborrow_for_world(&mut self.partition_manager, &self.host_trigger_world, &self.team_factory),
                    true,
                    Some(&self.logic_random),
                )
        };
        // ActiveBody.cpp:583-593 invokes DamageModuleInterface::onDamage only
        // when current health actually decreased. SpawnBehavior uses that
        // callback to forward the post-armor DamageInfo amount to each exact
        // live roster child; keep it behind the released victim borrow so the
        // child mutations cannot alias the parent Body callback.
        if self
            .objects
            .get(&victim_id)
            .is_some_and(|victim| victim.health.current < before_hp)
        {
            if let Some(actual_damage) = application
                .actual_damage_dealt()
                .filter(|actual_damage| *actual_damage > 0.0)
            {
                self.apply_spawn_behavior_slaver_damage(victim_id, actual_damage);
            }
        }
        if let Some(continuation) = application.take_kill_pilot() {
            if continuation.action == KillPilotAction::StationaryRiderChange {
                // C++ ActiveBody.cpp:386-397: stationary RiderChange bike evacuates
                // instantly (which scuttles the bike), then damager->scoreTheKill(rider)
                // and rider->kill().
                let Some((birth, riders)) = self.objects.get(&victim_id).map(|victim| {
                    (
                        std::sync::Arc::downgrade(&victim.visual_draw_identity_token),
                        victim.contained_unit_ids().to_vec(),
                    )
                }) else {
                    return Ok(None);
                };
                let first_rider = riders.first().copied();
                for rider_id in &riders {
                    if !self.rider_change_remove_occupant_with_effects(
                        victim_id,
                        *rider_id,
                        effects,
                    ) {
                        if let Some(victim) = self.objects.get_mut(&victim_id) {
                            victim.remove_occupant_with_partition_owner(
                                *rider_id,
                                &mut self.ownership_events,
                                &mut self.partition_manager,
                            );
                            victim.rider_change.mark_scuttled(self.frame);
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
                    victim.rider_change.mark_scuttled(self.frame);
                }
                if let Some(rider_id) = first_rider {
                    if let Some(damager_id) = continuation.source
                        && self.objects.contains_key(&damager_id)
                        && self.objects.contains_key(&rider_id)
                    {
                        self.score_the_kill_experience_with_effects_and_interpreter(
                            damager_id,
                            rider_id,
                            None,
                            effects,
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
                if !self.object_birth_matches(victim_id, &birth) {
                    return Ok(None);
                }
            } else if continuation.action == KillPilotAction::Unman {
                let Some(victim) = self.objects.get_mut(&victim_id) else {
                    return Ok(None);
                };
                let birth = std::sync::Arc::downgrade(&victim.visual_draw_identity_token);
                if !victim.is_unmanned() {
                    victim.status.unmanned_owner_team = Some(victim.team);
                    victim.status.unmanned_owner_player_id = victim.owner_player_id;
                }
                // ActiveBody.cpp:400-413. Disable runs its power, radar and
                // car-bomb callbacks before deselection, virtual Idle and Team.
                self.set_owned_unmanned(victim_id, effects)?;
                if !self.object_birth_matches(victim_id, &birth) {
                    return Ok(None);
                }
                self.deselect_drawable(victim_id);
                self.unit_command_ai_idle_owned_with_effects(victim_id, effects)?;
                if !self.object_birth_matches(victim_id, &birth) {
                    return Ok(None);
                }
                self.transfer_unmanned_to_neutral_team(victim_id, effects)?;
                if !self.object_birth_matches(victim_id, &birth) {
                    return Ok(None);
                }
            }
            if let Some(transition) = continuation.transition.as_ref() {
                let Some(victim) = self.objects.get(&victim_id) else {
                    return Ok(None);
                };
                let rider_identity = self.live_draw_playback_identity(victim);
                self.execute_receiving_transition_damage_fx(
                    victim_id,
                    &rider_identity,
                    transition.clone(),
                    continuation.source_fx.as_ref(),
                    self.frame,
                    callback_player,
                    effects,
                )?;
                if !self.objects.get(&victim_id).is_some_and(|object| {
                    self.live_draw_playback_identity(object) == rider_identity
                }) {
                    return Ok(None);
                }
            }

            #[cfg(feature = "game_client")]
            {
                let environment = self.observe_object_fx_environment_for(victim_id);
                Self::with_object_fx_services(
                    &mut self.session_view,
                    &mut self.queued_audio_events,
                    callback_player,
                    self.world_services.shroud(),
                    effects,
                    &environment,
                    self.world_services.terrain(),
                    &self.pathfinding_system.grid,
                    &self.logic_random,
                    |view| {
                        let players = &mut self.players;
                        let Some(victim) = self.objects.get_mut(&victim_id) else {
                            return;
                        };
                        victim.finish_kill_pilot_after_transition(
                            &continuation,
                            &mut self.health_events,
                            |effect| {
                                Self::apply_body_player_effect(
                                    players,
                                    frame,
                                    &source_players,
                                    effect,
                                )
                            },
                            &mut |object, effect, source| {
                                let source = if matches!(
                                    &effect,
                                    crate::game_logic::object::BodyStateFx::ArmorDamage { .. }
                                ) {
                                    continuation.source_fx.as_ref()
                                } else {
                                    source
                                };
                                let secondary_id = if matches!(
                                    &effect,
                                    crate::game_logic::object::BodyStateFx::ArmorDamage { .. }
                                ) {
                                    source.map(|source| ObjectId(source.id))
                                } else {
                                    object.last_damage_source
                                };
                                let secondary = begin_secondaries
                                    .iter()
                                    .flatten()
                                    .find(|pose| Some(ObjectId(pose.id)) == secondary_id);
                                Self::execute_body_state_fx_with_view(
                                    object,
                                    effect,
                                    source,
                                    secondary,
                                    callback_player,
                                    self.world_services.shroud(),
                                    &mut self.combat_particles,
                                    frame,
                                    &self.damage_fx_definitions,
                                    view,
                                );
                            },
                        );
                    },
                );
            }
            #[cfg(not(feature = "game_client"))]
            {
                let mut body_particles =
                    crate::game_logic::body_particle_runtime::HeadlessBodyParticleUpdate {
                        source: callback_player.and_then(|player| {
                            self.current_native_slave_source(victim_id, player).ok()
                        }),
                        pristine_bones: effects.pristine_bones,
                        particles: &mut self.combat_particles,
                        random: &mut self.session_view.client_random,
                        player: callback_player,
                        services: &self.world_services,
                        frame: frame as u32,
                    };
                let players = &mut self.players;
                if let Some(victim) = self.objects.get_mut(&victim_id) {
                    victim.finish_kill_pilot_after_transition(
                        &continuation,
                        &mut self.health_events,
                        |effect| {
                            Self::apply_body_player_effect(players, frame, &source_players, effect)
                        },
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
        let victim = self
            .objects
            .get(&victim_id)
            .expect("Body phase preserves receiving victim");
        let hp_lost = (before_hp - victim.health.current).max(0.0);
        let hp_gained = (victim.health.current - before_hp).max(0.0);
        let victim_identity = self.live_draw_playback_identity(victim);
        let victim_position = victim.get_position();
        let victim_team = victim.team;
        let subdued_producer = can_subdue_active_producer && victim.status.disabled_subdued;
        self.admit_object_drawable_deselection(victim_id);
        self.admit_host_radar_disabled_edges(victim_id);
        if subdued_producer {
            self.admit_owned_producer_energy_edge(victim_id, true);
        }
        // CPP ActiveBody585–600 calls onDamage before scoreTheKill/onDie.
        // Release the body loan before forceFireWeapon can damage other owners
        // or reenter this same object; every next hit resolves it afresh.
        let mut reaction_callback_ran = false;
        let mut transition_callback_ran = false;
        let has_installed_reaction_weapons = self
            .objects
            .get(&victim_id)
            .is_some_and(|object| !object.temporary_weapon_runtime.damaged.is_empty());
        let healing = damage_type == crate::game_logic::combat::DamageType::Healing;
        // ActiveBody.cpp:824 admits onHealing only for a real health increase;
        // clamping an already over-maximum Body downward is not onDamage.
        let authored_callbacks = if (!healing && hp_lost > 0.0) || (healing && hp_gained > 0.0) {
            self.run_authored_mine_and_weapon_damage_callbacks(
                victim_id,
                application.actual_damage_dealt().unwrap_or(hp_lost),
                source_id,
                damage_type,
                healing,
                effects,
            )?
        } else {
            None
        };
        if let Some(ran) = authored_callbacks {
            reaction_callback_ran = ran;
        } else if hp_lost > 0.0 && !healing && has_installed_reaction_weapons {
            if let Some(actual_damage) = application.actual_damage_dealt() {
                // Offer source-ordered modules before bridge/state/Die callbacks.
                reaction_callback_ran = true;
                self.execute_temporary_weapon_on_damage_with_effects(
                    victim_id,
                    actual_damage,
                    damage_type.to_store() as u32,
                    effects,
                )?;
            }
        }
        if reaction_callback_ran
            && !self
                .objects
                .get(&victim_id)
                .is_some_and(|object| self.live_draw_playback_identity(object) == victim_identity)
        {
            // A reentrant callback retired/reset this incarnation. Its
            // continuation must never be completed against a replacement ID.
            return Ok(None);
        }
        let bridge_callbacks = application.bridge_callbacks();
        if let Some(callbacks) = bridge_callbacks {
            self.complete_owned_bridge_body_callbacks_with_effects(callbacks, effects)?;
            if !self
                .objects
                .get(&victim_id)
                .is_some_and(|object| self.live_draw_playback_identity(object) == victim_identity)
            {
                return Ok(None);
            }
        }
        let callback_source = application
            .source_id()
            .and_then(|id| self.objects.get(&id))
            .map(crate::game_logic::host_transition_damage_fx::snapshot_damage_fx_source);
        #[cfg(feature = "game_client")]
        let callback_player = self.local_player_id();
        #[cfg(feature = "game_client")]
        let callback_secondary = self.observe_fx_list_die_secondary(victim_id);
        #[cfg(feature = "game_client")]
        let fx_operation_environment = self.observe_object_fx_environment_for(victim_id);
        #[cfg(feature = "game_client")]
        let mut transition_yield = None;
        #[cfg(feature = "game_client")]
        Self::with_object_fx_services(
            &mut self.session_view,
            &mut self.queued_audio_events,
            callback_player,
            self.world_services.shroud(),
            effects,
            &fx_operation_environment,
            self.world_services.terrain(),
            &self.pathfinding_system.grid,
            &self.logic_random,
            |view| {
                if let Some(victim) = self.objects.get_mut(&victim_id) {
                    transition_yield = application.complete_body_state_callbacks_yield_transition(
                        victim,
                        callback_source.as_ref(),
                        &self.logic_random,
                        &mut |object, effect, source| {
                            Self::execute_body_state_fx_with_view(
                                object,
                                effect,
                                source,
                                callback_secondary.as_ref(),
                                callback_player,
                                self.world_services.shroud(),
                                &mut self.combat_particles,
                                self.frame,
                                &self.damage_fx_definitions,
                                view,
                            );
                        },
                    );
                }
            },
        );
        #[cfg(feature = "game_client")]
        if let Some(event) = transition_yield.take() {
            transition_callback_ran = true;
            self.execute_receiving_transition_damage_fx(
                victim_id,
                &victim_identity,
                event,
                callback_source.as_ref(),
                self.frame,
                callback_player,
                effects,
            )?;
            if !self
                .objects
                .get(&victim_id)
                .is_some_and(|object| self.live_draw_playback_identity(object) == victim_identity)
            {
                return Ok(None);
            }
            let environment = self.observe_object_fx_environment_for(victim_id);
            Self::with_object_fx_services(
                &mut self.session_view,
                &mut self.queued_audio_events,
                callback_player,
                self.world_services.shroud(),
                effects,
                &environment,
                self.world_services.terrain(),
                &self.pathfinding_system.grid,
                &self.logic_random,
                |view| {
                    if let Some(victim) = self.objects.get_mut(&victim_id) {
                        application.finish_body_state_callbacks_after_transition(
                            victim,
                            callback_source.as_ref(),
                            &self.logic_random,
                            &mut |object, effect, source| {
                                Self::execute_body_state_fx_with_view(
                                    object,
                                    effect,
                                    source,
                                    callback_secondary.as_ref(),
                                    callback_player,
                                    self.world_services.shroud(),
                                    &mut self.combat_particles,
                                    self.frame,
                                    &self.damage_fx_definitions,
                                    view,
                                );
                            },
                        );
                    }
                },
            );
        }
        #[cfg(not(feature = "game_client"))]
        let mut transition_yield = None;
        #[cfg(not(feature = "game_client"))]
        let body_particle_player = self.local_player_id();
        #[cfg(not(feature = "game_client"))]
        let mut body_particles =
            crate::game_logic::body_particle_runtime::HeadlessBodyParticleUpdate {
                source: body_particle_player
                    .and_then(|player| self.current_native_slave_source(victim_id, player).ok()),
                pristine_bones: effects.pristine_bones,
                particles: &mut self.combat_particles,
                random: &mut self.session_view.client_random,
                player: body_particle_player,
                services: &self.world_services,
                frame: self.frame,
            };
        #[cfg(not(feature = "game_client"))]
        if let Some(victim) = self.objects.get_mut(&victim_id) {
            transition_yield = application.complete_body_state_callbacks_yield_transition(
                victim,
                callback_source.as_ref(),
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
        #[cfg(not(feature = "game_client"))]
        if let Some(event) = transition_yield.take() {
            transition_callback_ran = true;
            self.execute_receiving_transition_damage_fx(
                victim_id,
                &victim_identity,
                event,
                callback_source.as_ref(),
                self.frame,
                body_particle_player,
                effects,
            )?;
            if !self
                .objects
                .get(&victim_id)
                .is_some_and(|object| self.live_draw_playback_identity(object) == victim_identity)
            {
                return Ok(None);
            }
            let same_victim = self
                .objects
                .get(&victim_id)
                .is_some_and(|victim| self.live_draw_playback_identity(victim) == victim_identity);
            if same_victim {
                let body_particle_player = self.local_player_id();
                let mut body_particles =
                    crate::game_logic::body_particle_runtime::HeadlessBodyParticleUpdate {
                        source: body_particle_player.and_then(|player| {
                            self.current_native_slave_source(victim_id, player).ok()
                        }),
                        pristine_bones: effects.pristine_bones,
                        particles: &mut self.combat_particles,
                        random: &mut self.session_view.client_random,
                        player: body_particle_player,
                        services: &self.world_services,
                        frame: self.frame,
                    };
                if let Some(victim) = self.objects.get_mut(&victim_id) {
                    application.finish_body_state_callbacks_after_transition(
                        victim,
                        callback_source.as_ref(),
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
        // Original ActiveBody rereads live health after synchronous callbacks.
        let killed =
            if (bridge_callbacks.is_some() || reaction_callback_ran || transition_callback_ran)
                && damage_type != crate::game_logic::combat::DamageType::Healing
            {
                // CPP MinefieldBehavior::onDamage runs before ActiveBody's die
                // check and either detonates remaining charges or restores an
                // empty regenerating pad to MIN_HEALTH. The mine sync owner
                // finishes that pad's death after its callback, as Object does.
                before_hp > 0.0
                    && self.objects.get(&victim_id).is_some_and(|o| {
                        o.health.current <= 0.0
                            && !o
                                .mine_data
                                .as_ref()
                                .is_some_and(|md| md.defers_lethal_body_destroy())
                    })
            } else {
                application.killed()
            };
        if bridge_callbacks.is_some() || reaction_callback_ran || transition_callback_ran {
            application.set_killed_after_callbacks(killed);
        }
        if killed {
            // Keep the existing once-only gates and XP-sink routing. Do not
            // predict a promotion or cache XP before the callbacks.
            // CPP InactiveBody calls only onDie, never ActiveBody's
            // scoreTheKill phase or damage/healing callbacks.
            if !self
                .objects
                .get(&victim_id)
                .is_some_and(|object| object.is_inactive_body())
            {
                if let Some(source) = source_id {
                    self.award_score_the_kill_experience_with_effects_and_interpreter(
                        source,
                        victim_id,
                        context.topple_interpreter(),
                        effects,
                    )
                    .expect("damage kill XP callback must complete");
                }
            }
            // The XP promotion callback can reenter world code and replace the
            // victim under the same numeric ID. Do not run onDie against that
            // new birth; this method already owns the original identity.
            if !self
                .objects
                .get(&victim_id)
                .is_some_and(|object| self.live_draw_playback_identity(object) == victim_identity)
            {
                return Ok(None);
            }
            let killer_team = killer_team_override
                .or_else(|| source_id.and_then(|id| self.objects.get(&id).map(|obj| obj.team)));
            self.mark_object_for_destruction_with_topple_with_effects(
                victim_id,
                killer_team,
                crate::game_logic::object::OnDieInput {
                    source: source_id,
                    damage_type,
                    death_type,
                    actual_damage_dealt: application.actual_damage_dealt().unwrap_or(hp_lost),
                    actual_damage_clipped: hp_lost,
                },
                context.topple_interpreter(),
                effects,
            )?;
        }
        let actual_damage_dealt = application.actual_damage_dealt().unwrap_or(0.0);
        let source = application
            .source_id()
            .and_then(|id| self.objects.get(&id))
            .map(crate::game_logic::host_transition_damage_fx::snapshot_damage_fx_source);
        // mark_object_for_destruction queues final removal; the synchronous
        // onDie boundary must leave the victim installed for its DamageFX.
        #[cfg(feature = "game_client")]
        let armor_player = self.local_player_id();
        #[cfg(feature = "game_client")]
        let armor_secondary = application
            .source_id()
            .and_then(|id| self.objects.get(&id))
            .map(|object| {
                Self::observe_host_fx_object(object, armor_player, self.world_services.shroud())
            });
        #[cfg(feature = "game_client")]
        let fx_operation_environment = self.observe_object_fx_environment_for(victim_id);
        #[cfg(feature = "game_client")]
        let after_fx = Self::with_object_fx_services(
            &mut self.session_view,
            &mut self.queued_audio_events,
            armor_player,
            self.world_services.shroud(),
            effects,
            &fx_operation_environment,
            self.world_services.terrain(),
            &self.pathfinding_system.grid,
            &self.logic_random,
            |view| {
                let victim = self
                    .objects
                    .get_mut(&victim_id)
                    .expect("damage victim remains installed until destroy-list cleanup");
                application.dispatch_damage_fx_with_body_fx(
                    victim,
                    source.as_ref(),
                    &mut |object, effect, source| {
                        Self::execute_body_state_fx_with_view(
                            object,
                            effect,
                            source,
                            armor_secondary.as_ref(),
                            armor_player,
                            self.world_services.shroud(),
                            &mut self.combat_particles,
                            self.frame,
                            &self.damage_fx_definitions,
                            view,
                        )
                    },
                )
            },
        );
        #[cfg(not(feature = "game_client"))]
        let after_fx = {
            let body_particle_player = self.local_player_id();
            #[cfg(not(feature = "game_client"))]
            let mut body_particles =
                crate::game_logic::body_particle_runtime::HeadlessBodyParticleUpdate {
                    source: body_particle_player.and_then(|player| {
                        self.current_native_slave_source(victim_id, player).ok()
                    }),
                    pristine_bones: effects.pristine_bones,
                    particles: &mut self.combat_particles,
                    random: &mut self.session_view.client_random,
                    player: body_particle_player,
                    services: &self.world_services,
                    frame: self.frame,
                };
            let victim = self
                .objects
                .get_mut(&victim_id)
                .expect("damage victim remains installed until destroy-list cleanup");
            application.dispatch_damage_fx_with_body_fx(
                victim,
                source.as_ref(),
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
        let enable_repulsors = self.enable_repulsors;
        #[cfg(feature = "game_client")]
        let finish_secondary = self.observe_fx_list_die_secondary(victim_id);
        #[cfg(feature = "game_client")]
        let finish_player = self.local_player_id();
        #[cfg(feature = "game_client")]
        let fx_operation_environment = self.observe_object_fx_environment_for(victim_id);
        let body_particle_player = self.local_player_id();
        #[cfg(not(feature = "game_client"))]
        let mut body_particles =
            crate::game_logic::body_particle_runtime::HeadlessBodyParticleUpdate {
                source: body_particle_player
                    .and_then(|player| self.current_native_slave_source(victim_id, player).ok()),
                pristine_bones: effects.pristine_bones,
                particles: &mut self.combat_particles,
                random: &mut self.session_view.client_random,
                player: body_particle_player,
                services: &self.world_services,
                frame: self.frame,
            };
        #[cfg(feature = "game_client")]
        let destroyed = Self::with_object_fx_services(
            &mut self.session_view,
            &mut self.queued_audio_events,
            finish_player,
            self.world_services.shroud(),
            effects,
            &fx_operation_environment,
            self.world_services.terrain(),
            &self.pathfinding_system.grid,
            &self.logic_random,
            |view| {
                let victim = self
                    .objects
                    .get_mut(&victim_id)
                    .expect("post-FX victim remains installed until destroy-list cleanup");
                after_fx.finish_with_body_fx_and_partition(
                    victim,
                    source.as_ref(),
                    enable_repulsors,
                    &mut |object, effect, source| {
                        Self::execute_body_state_fx_with_view(
                            object,
                            effect,
                            source,
                            finish_secondary.as_ref(),
                            finish_player,
                            self.world_services.shroud(),
                            &mut self.combat_particles,
                            self.frame,
                            &self.damage_fx_definitions,
                            view,
                        )
                    },
                    self.frame,
                    &mut self.partition_manager,
                    Some(&self.logic_random),
                )
            },
        );
        #[cfg(not(feature = "game_client"))]
        let destroyed = {
            let victim = self
                .objects
                .get_mut(&victim_id)
                .expect("post-FX victim remains installed until destroy-list cleanup");
            after_fx.finish_with_body_fx_and_partition(
                victim,
                source.as_ref(),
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
        Ok(Some(OwnedDamageResult {
            destroyed,
            hp_lost,
            actual_damage_dealt,
            victim_position,
            victim_team,
        }))
    }

    fn try_owned_hive_structure_damage(
        &mut self,
        victim_id: ObjectId,
        damage: f32,
        source_id: Option<ObjectId>,
        damage_type: crate::game_logic::combat::DamageType,
        death_type: crate::game_logic::host_usa_pilot::HostDeathType,
        fx_override: Option<crate::game_logic::combat::DamageType>,
        killer_team_override: Option<Team>,
        after_damage_fx: &mut Option<impl FnOnce(&mut Self, ObjectId)>,
        context: &DamageHitContext,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<Option<OwnedDamageResult>> {
        use crate::game_logic::host_base_defense::{
            HostHiveDamageClass, hive_damage_class_for_type,
        };

        let (template_name, position, team, hive) = {
            let Some(parent) = self.objects.get(&victim_id) else { return Ok(None) };
            (
                parent.template_name.clone(),
                parent.get_position(),
                parent.team,
                parent.is_kind_of(crate::game_logic::KindOf::SpawnsAreTheWeapons),
            )
        };
        // HiveStructureBody delegates to SpawnBehavior only when the receiving
        // object actually has that interface. Name similarity alone is not
        // enough: otherwise this path would swallow damage C++ sends to the
        // ordinary structure body.
        let Some(parent) = self.objects.get(&victim_id) else {
            return Ok(None);
        };
        let authored_hive_body = parent
            .thing()
            .template
            .receiving_object_definition
            .as_ref()
            .map(|definition| {
                definition
                    .behavior_modules
                    .iter()
                    .find(|module| {
                        crate::game_logic::thing::BodyKind::from_module_class(&module.class_name)
                            .is_some()
                    })
                    .is_some_and(|module| {
                        module.class_name.eq_ignore_ascii_case("HiveStructureBody")
                    })
            })
            // Programmatic templates have no admitted object definition; they
            // carry the authored KINDOF_SPAWNS_ARE_THE_WEAPONS hive identity.
            // Once a receiving definition exists, its effective Body class is
            // authoritative and an ActiveBody spawner is not a HiveBody.
            .unwrap_or(hive);
        if !authored_hive_body {
            return Ok(None);
        }
        // C++ HiveStructureBody.cpp:55-100: SpawnBehavior interface first,
        // else the Contain module's riders; neither means ordinary Body.
        let spawn_roster = GameLogic::supports_spawn_behavior_child_roster(parent);
        if !spawn_roster
            && parent.thing().template.contain_module.kind
                == crate::game_logic::ContainModuleKind::None
        {
            return Ok(None);
        }
        // The effective typed body belongs to this receiving template. A
        // synthetic template with no admitted definition keeps the legacy
        // host matrix; admitted content never falls back to that matrix.
        let (propagate, swallow) = if parent
            .thing()
            .template
            .receiving_object_definition
            .is_some()
        {
            let data = parent
                .thing()
                .template
                .receiving_client_template
                .as_ref()
                .and_then(|receiving| {
                    receiving.behavior_modules().iter().find(|entry| {
                        entry
                            .name
                            .as_str()
                            .eq_ignore_ascii_case("HiveStructureBody")
                    })
                })
                .and_then(|entry| {
                    let data = entry.data.read();
                    let data = data.as_any().downcast_ref::<
                        gamelogic::object::body::hive_structure_body::HiveStructureBodyModuleData,
                    >()?;
                    let kind = damage_type.to_store();
                    Some((
                        data.damage_types_to_propagate_to_slaves.test_damage_type(kind),
                        data.damage_types_to_swallow.test_damage_type(kind),
                    ))
                });
            let Some(data) = data else {
                log::error!(
                    "Admitted HiveStructureBody for '{}' has no typed receiving module data",
                    template_name
                );
                // Keep invalid admission from becoming an ordinary hull hit.
                return Ok(Some(OwnedDamageResult {
                    destroyed: false,
                    hp_lost: 0.0,
                    actual_damage_dealt: 0.0,
                    victim_position: position,
                    victim_team: team,
                }));
            };
            data
        } else {
            let class = hive_damage_class_for_type(damage_type);
            (
                class != HostHiveDamageClass::HitStructure,
                class == HostHiveDamageClass::SwallowIfNoSlaves,
            )
        };
        if !propagate {
            return Ok(None);
        }
        let Some(source) = source_id.and_then(|id| self.objects.get(&id)) else {
            // HiveStructureBody only searches/forwards/swallow when its source
            // Object resolves. Missing source falls through to the structure.
            return Ok(None);
        };
        let source_position = source.get_position();
        let mut closest: Option<(ObjectId, f32)> = None;
        if !spawn_roster {
            // OpenContain::getClosestRider: FROM_CENTER_2D over m_containList,
            // replacing only on a strictly closer rider.
            let riders = self
                .objects
                .get(&victim_id)
                .map(|parent| parent.contained_units())
                .unwrap_or_default();
            for rider_id in riders {
                let Some(rider) = self.objects.get(&rider_id) else {
                    continue;
                };
                let p = rider.get_position();
                let dx = p.x - source_position.x;
                let dz = p.z - source_position.z;
                let distance = dx * dx + dz * dz;
                if closest.is_none_or(|(_, best)| distance < best) {
                    closest = Some((rider_id, distance));
                }
            }
        }
        let children = if spawn_roster {
            self.objects
                .get(&victim_id)
                .map(|parent| parent.spawn_behavior.child_births())
                .unwrap_or_default()
        } else {
            Vec::new()
        };
        for (child_id, birth) in &children {
            let Some(child) = self.objects.get(child_id) else {
                continue;
            };
            let Some(parent) = self.objects.get(&victim_id) else {
                break;
            };
            if !parent.spawn_behavior_child_birth_matches(*child_id, birth, child) {
                continue;
            }
            let p = child.get_position();
            let dx = p.x - source_position.x;
            let dz = p.z - source_position.z;
            let distance = dx * dx + dz * dz;
            if closest.is_none_or(|(_, best)| distance < best) {
                // Strictly less preserves C++'s first roster entry on ties.
                closest = Some((*child_id, distance));
            }
        }
        let closest = closest.map(|(child_id, _)| child_id);

        if let Some(child_id) = closest {
            let Some(child_before) = self.objects.get(&child_id).map(|child| child.health.current) else { return Ok(None) };
            let Some(child_after_fx) = after_damage_fx.take() else { return Ok(None) };
            let child_context = context.clone();
            let child_result = self.apply_owned_damage_with_killer_team_and_after_fx_with_effects(
                child_id,
                damage,
                source_id,
                damage_type,
                death_type,
                fx_override,
                &child_context,
                killer_team_override,
                child_after_fx,
                effects,
            )?;
            let Some(child_result) = child_result else {
                // The synchronous Body callback re-entered and retired the
                // selected birth. C++ still returns from HiveStructureBody;
                // do not fall through and damage the parent hull.
                return Ok(Some(OwnedDamageResult {
                    destroyed: false,
                    hp_lost: 0.0,
                    actual_damage_dealt: 0.0,
                    victim_position: position,
                    victim_team: team,
                }));
            };
            let child_alive = self
                .objects
                .get(&child_id)
                .is_some_and(|child| child.health.is_alive());
            let child_on_die_started = self
                .objects
                .get(&child_id)
                .is_some_and(|child| child.status.on_die_started);
            self.combat_system.note_kill_for_on_die(
                child_id,
                child_before,
                child_result.destroyed,
                child_alive,
                child_on_die_started,
            );
            if let Some(force) = context.shock_wave_force()
                && let Some(child) = self.objects.get_mut(&child_id)
            {
                let _ = child.apply_shock_wave_impulse_with_operation(
                    force,
                    self.frame,
                    &mut effects.reborrow_for_world(&mut self.partition_manager, &self.host_trigger_world, &self.team_factory),
                );
            }
            self.combat_system.queue_under_attack_if_dealt(
                child_id,
                damage_type,
                child_result.actual_damage_dealt,
            );
            return Ok(Some(OwnedDamageResult {
                destroyed: false,
                hp_lost: child_result.hp_lost,
                actual_damage_dealt: child_result.actual_damage_dealt,
                victim_position: position,
                victim_team: team,
            }));
        }
        if swallow {
            let _ = (damage, context);
            return Ok(Some(OwnedDamageResult {
                destroyed: false,
                hp_lost: 0.0,
                actual_damage_dealt: 0.0,
                victim_position: position,
                victim_team: team,
            }));
        }
        Ok(None)
    }
}

#[derive(Default)]
struct MaterializedShot {
    damage: Option<crate::game_logic::combat::LiveProjectilelessDelayedDamage>,
    projectile: Option<ObjectId>,
}

impl GameLogic {
    /// Complete one selected queued batch without detaching the CombatSystem.
    /// C++ ActiveBody.cpp:640–653 requires XP/onDie before fresh-source FX.
    /// Resolve only this accepted shot; earlier queued shots keep their phase.
    pub(in crate::game_logic) fn materialize_owned_passive_shot(
        &mut self,
        pending: crate::game_logic::combat::PendingProjectile,
    ) -> generals_sim::GameLogicResult<()> {
        self.materialize_owned_passive_shot_with_effects(
            pending,
            None,
            &mut Default::default(),
        )
    }

    pub(in crate::game_logic) fn materialize_owned_passive_shot_with_effects(
        &mut self,
        pending: crate::game_logic::combat::PendingProjectile,
        accepted_rule: Option<&generals_sim::weapon::WeaponDefinition>,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        let ready = self.materialize_owned_shot_with_effects(
            pending,
            accepted_rule,
            None,
            effects,
        )?;
        self.update_projectile_weapon_bonus_upgrades(None);
        if let Some(shot) = ready.damage {
            let limit = self.combat_system.historic_damage_limit();
            let events = self.prepare_owned_projectileless_impact(&shot, limit);
            for event in events {
                self.apply_owned_combat_damage_with_effects(&event, effects)?;
            }
        }
        Ok(())
    }

    /// Prepare the accepted impact using the weapon fields frozen at fire time.
    fn prepare_owned_projectileless_impact(
        &mut self,
        shot: &crate::game_logic::combat::LiveProjectilelessDelayedDamage,
        historic_limit: u32,
    ) -> Vec<crate::game_logic::combat::DamageEvent> {
        self.combat_system.prepare_projectileless_delayed_shot(
            shot,
            self.objects.read(),
            self.frame,
            historic_limit,
        )
    }

    /// Weapon.cpp:1010-1032: the authored LaserName beam is born before the
    /// same shot's Body damage, aimed at the already-resolved scatter aim.
    /// Non-projectile attached targets on the ground get the +10 raise.
    fn emit_accepted_weapon_laser(
        &mut self,
        shot: &crate::game_logic::combat::LiveProjectilelessDelayedDamage,
        target: Option<ObjectId>,
        accepted_rule: Option<&generals_sim::weapon::WeaponDefinition>,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) {
        let rule = accepted_rule.or_else(|| {
            self.weapon_definitions
                .as_ref()?
                .get(&shot.weapon_key().to_ascii_lowercase())
                .map(AsRef::as_ref)
        });
        let Some(rule) = rule.filter(|rule| rule.is_laser()) else {
            return;
        };
        let (name, bone) = (rule.laser_name.clone(), rule.laser_bone_name.clone());
        let (source, from, mut to) = shot.laser_endpoints();
        if target
            .and_then(|id| self.objects.lookup(&id))
            .is_some_and(|object| {
                !object.is_kind_of(crate::game_logic::KindOf::Projectile)
                    && !object.status.airborne_target
            })
        {
            to.y += 10.0;
        }
        self.weapon_lasers
            .push(crate::game_logic::host_weapon_laser::ResidualWeaponLaser::with_bone(
                name.clone(),
                bone,
                source,
                target,
                (from.x, from.y, from.z),
                (to.x, to.y, to.z),
                self.frame,
            ));
        let _ = self.spawn_weapon_laser_beam_object_with_effects(
            &name, source, target, from, to, effects,
        );
    }

    /// Materialize the batch selected at the existing queue boundary. Shots
    /// accepted reentrantly remain queued for the next boundary.
    pub(in crate::game_logic) fn materialize_owned_queued_projectiles_with_effects(
        &mut self,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        let pending = self.combat_system.take_pending_projectiles();
        for shot in pending {
            if let Some(immediate) = self
                .materialize_owned_shot_with_effects(shot, None, None, effects)?
                .damage
            {
                self.combat_system.defer_projectileless_shot(immediate);
            }
        }
        Ok(())
    }

    /// Resolve the projectile object name exactly as the receiving ThingFactory
    /// template would be inspected by Weapon.cpp:397-405 and 1118-1142. The
    /// supported flight profile is only payload data after that resolution; it
    /// is not evidence that the object template exists.
    fn receiving_projectile_resolution(
        &self,
        name: &str,
        has_flight_profile: bool,
    ) -> ReceivingProjectileResolution {
        use crate::game_logic::projectile_definitions::ProjectileUpdateFamily;

        let name = name.trim();
        if name.is_empty() || name.eq_ignore_ascii_case("none") {
            return ReceivingProjectileResolution::Projectileless;
        }
        use crate::game_logic::projectile_definitions::ProjectileTemplateResolution;
        match self.projectile_definitions.template_resolution(name) {
            ProjectileTemplateResolution::Absent => ReceivingProjectileResolution::Projectileless,
            ProjectileTemplateResolution::NoProjectileUpdateInterface => {
                ReceivingProjectileResolution::PlaceAtDestination
            }
            ProjectileTemplateResolution::ProjectileUpdate(family) => match family {
                ProjectileUpdateFamily::MissileAI | ProjectileUpdateFamily::DumbProjectile
                    if has_flight_profile =>
                {
                    ReceivingProjectileResolution::Flight
                }
                family => ReceivingProjectileResolution::Unsupported(family),
            },
        }
    }

    fn create_accepted_projectile_actor(
        &mut self,
        name: &str,
        team: Team,
        owner: Option<u32>,
        position: Vec3,
        team_id: Option<u32>,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<(ObjectId, (u64, u64))> {
        match self.create_projectile_with_birth_checked(name, team, owner, position, team_id, effects) {
            Ok(Some(birth)) => Ok(birth),
            Ok(None) => Err(generals_sim::GameLogicError::Configuration(format!(
                "Could not create projectile {name}"
            ))),
            Err(error) => {
                if let Some((id, birth)) = error.committed
                    && self.spawn_identity_matches(id, birth.0, birth.1)
                {
                    self.destroy_object_with_effects(id, effects)?;
                }
                Err(error.error)
            }
        }
    }

    /// DeliverPayloadAIUpdate dispatches an existing payload template with a
    /// separate warhead. Ordinary Weapon fire FX, scatter, and barrels do not run.
    pub(in crate::game_logic) fn release_visible_missile(
        &mut self,
        mut shot: crate::game_logic::combat::PendingProjectile,
        payload_template: &str,
        inherited_velocity_per_frame: Option<Vec3>,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<Option<ObjectId>> {
        let Some(profile) = self.projectile_definitions.get(payload_template) else {
            return Ok(None);
        };
        if !matches!(profile.flight, crate::game_logic::weapon_bootstrap::HostProjectileFlight::Missile(_)) {
            return Ok(None);
        }
        shot.projectile_object_name = payload_template.to_owned();
        shot.projectile_lifecycle = Some(profile.lifecycle);
        shot.selected_weapon_is_laser = false;
        shot.stream_binding = None;
        shot.fire_fx_name.clear();
        shot.fire_ocl_name.clear();
        shot.scatter_radius = 0.0;
        Ok(self
            .materialize_owned_shot_with_effects(
                shot,
                None,
                inherited_velocity_per_frame,
                effects,
            )?
            .projectile)
    }

    fn materialize_owned_shot_with_effects(
        &mut self,
        pending: crate::game_logic::combat::PendingProjectile,
        accepted_rule: Option<&generals_sim::weapon::WeaponDefinition>,
        inherited_velocity_per_frame: Option<Vec3>,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<MaterializedShot> {
        use crate::game_logic::combat::{
            MaterializedWeaponShot, ProjectilePlacement,
        };
        use crate::game_logic::weapon_bootstrap::HostProjectileFlight;

        let projectile_name = pending.projectile_object_name.clone();
        let profile = self.projectile_definitions.get(&projectile_name);
        let resolution = self.receiving_projectile_resolution(&projectile_name, profile.is_some());
        if let ReceivingProjectileResolution::Unsupported(family) = resolution {
            return Err(generals_sim::GameLogicError::Configuration(format!(
                "Projectile template '{projectile_name}' uses unsupported ProjectileUpdateInterface '{}' (C++ Weapon.cpp:1118-1135); receiving port boundary",
                family.class_name(),
            )));
        }
        let missile = profile.is_some_and(|profile| matches!(profile.flight, HostProjectileFlight::Missile(_)));
        let at_destination = matches!(resolution, ReceivingProjectileResolution::PlaceAtDestination);
        let profile_lifecycle = profile.map(|profile| profile.lifecycle);
        if !missile && matches!(
            pending.projectile_lifecycle,
            Some(crate::game_logic::weapon_bootstrap::HostProjectileLifecycle::Missile { .. })
        ) {
            return Err(generals_sim::GameLogicError::Configuration(format!(
                "Missile {projectile_name} has no receiving flight profile"
            )));
        }
        let source = pending.source_context;
        let source_object = self.objects.get(&pending.shooter_id);
        let team = source.map(|context| context.source_team)
            .or_else(|| source_object.map(|object| object.team))
            .unwrap_or(crate::game_logic::Team::Neutral);
        let owner = match source {
            Some(context) => context.source_owner_player_id,
            None => source_object.and_then(|object| object.owner_player_id),
        };
        let transform = source.and_then(|context| context.launch_transform).or_else(|| {
            source_object.map(|object| {
                let mut matrix = object.get_transform_matrix();
                matrix.w_axis = pending.shooter_pos.extend(1.0);
                matrix
            })
        });
        let velocity = source.map(|context| context.source_velocity)
            .or_else(|| source_object.map(|object| object.movement.velocity))
            .unwrap_or_default();
        let position = transform.map_or(pending.shooter_pos, |matrix| matrix.w_axis.truncate());
        // Weapon fire effects are emitted by the shared materializer even
        // when no aim remains. Do not run newObject/onCreate until the same
        // live-target-or-captured-position test can produce an aim.
        let has_aim = pending.target_pos.is_some()
            || pending.target_id.is_some_and(|id| self.objects.lookup(&id).is_some());
        let detonate_calls_kill = pending.projectile_lifecycle
            .or(profile_lifecycle)
            .is_some_and(crate::game_logic::weapon_bootstrap::HostProjectileLifecycle::detonate_calls_kill);
        let authored_flight = profile.is_some();
        let shooter_id = pending.shooter_id;
        let birth = if (authored_flight || detonate_calls_kill) && has_aim {
            if missile && transform.is_none() {
                return Err(generals_sim::GameLogicError::Configuration(format!(
                    "Missile {projectile_name} has no launch transform"
                )));
            }
            Some(self.create_accepted_projectile_actor(
                &projectile_name, team, owner, position,
                source.and_then(|context| context.projectile_team_id), effects,
            )?)
        } else {
            None
        };
        let placement = if at_destination {
            ProjectilePlacement::AtDestination
        } else if let Some((id, _)) = birth {
            ProjectilePlacement::ReceivingFlight(id)
        } else {
            ProjectilePlacement::StandaloneFlight
        };
        let accepted = crate::game_logic::combat::materialize_accepted_projectile(
            &mut self.combat_system,
            self.objects.read(),
            Some(&mut self.countermeasures),
            self.frame,
            pending,
            self.projectile_definitions.get(&projectile_name),
            self.projectile_definitions.geometry(&projectile_name),
            Some(&self.partition_manager),
            &mut self.object_ids,
            placement,
            &self.logic_random,
            Some(self.world_services.terrain()),
        );
        let ready = match accepted {
            Some(MaterializedWeaponShot::ImmediateDamage(damage)) => Some(damage),
            Some(MaterializedWeaponShot::Laser { damage, target }) => {
                // Weapon.cpp:1010-1032 births the beam before Body damage.
                self.emit_accepted_weapon_laser(&damage, target, accepted_rule, effects);
                Some(damage)
            }
            Some(MaterializedWeaponShot::PlaceProjectile(at)) => {
                let (id, birth) = self.create_accepted_projectile_actor(
                    &projectile_name, team, owner, Vec3::ZERO,
                    source.and_then(|context| context.projectile_team_id), effects,
                )?;
                if self.spawn_identity_matches(id, birth.0, birth.1) {
                    let actor = self.objects.get_mut(&id).expect("receiving projectile birth");
                    actor.producer_id = Some(shooter_id);
                    // C++ Weapon.cpp:1080-1088: producer binding precedes
                    // Player::applyBattlePlanBonusesForObject(projectile).
                    self.apply_battle_plan_bonuses_for_object(id);
                    self.bind_weapon_projectile_completion(shooter_id, id, effects);
                    let actor = self.objects.get_mut(&id).expect("receiving projectile birth");
                    actor.set_position_with_partition_owner(
                        at, self.frame, effects, &mut self.partition_manager,
                    );
                }
                return Ok(MaterializedShot::default());
            }
            None => None,
        };
        if let Some((id, birth)) = birth {
            let valid = self.spawn_identity_matches(id, birth.0, birth.1);
            if valid {
                // Weapon.cpp:1080-1081 — producer binds at fire time, before
                // the launch pose and flight callbacks.
                let actor = self.objects.get_mut(&id).expect("receiving projectile birth");
                actor.producer_id = Some(shooter_id);
                // C++ Weapon.cpp:1080-1088: producer binding precedes
                // Player::applyBattlePlanBonusesForObject(projectile).
                self.apply_battle_plan_bonuses_for_object(id);
                self.bind_weapon_projectile_completion(shooter_id, id, effects);
            }
            if !missile && valid {
                if let Some(projectile) = self.combat_system.projectile_mut(id) {
                    projectile.projectile_actor_birth = Some(birth);
                    let actor = self.objects.get_mut(&id).expect("receiving projectile birth");
                    actor.set_experience_sink(Some(shooter_id));
                    if let Some(pose) = transform {
                        actor.set_transform_matrix_with_partition_owner(
                            pose, self.frame, effects, &mut self.partition_manager,
                        );
                    }
                    return Ok(MaterializedShot { damage: ready, projectile: Some(id) });
                }
            }
            let motion = if missile && valid {
                match (
                    self.projectile_definitions.get(&projectile_name),
                    transform,
                    self.combat_system.get_projectiles().get(&id),
                    self.objects.get_mut(&id),
                ) {
                    (Some(profile), Some(transform), Some(projectile), Some(actor)) => {
                        let launch_target = projectile.flight_runtime.original_target_pos;
                        crate::game_logic::combat::launch_missile_motion(
                            actor,
                            profile,
                            transform,
                            velocity,
                            inherited_velocity_per_frame,
                            launch_target,
                            projectile.speed,
                            self.frame,
                        )
                        .map(|launched| {
                            // MissileAIUpdate.cpp:228-245 applies the motive
                            // force before installing the computed launch
                            // transform. The force direction is already fixed
                            // in the sim launch plan, so this ordering is
                            // observational rather than input-dependent.
                            actor.set_transform_matrix_with_partition_owner(
                                launched.pose, self.frame, effects, &mut self.partition_manager,
                            );
                            (launched.motion, launched.position, launched.velocity)
                        })
                    }
                    _ => None,
                }
            } else {
                None
            };
            if let Some((motion, position, velocity)) = motion {
                if let Some(projectile) = self.combat_system.projectile_mut(id) {
                    projectile.position = position;
                    projectile.velocity = velocity;
                    projectile.missile_motion = Some(motion);
                    projectile.projectile_actor_birth = Some(birth);
                    return Ok(MaterializedShot { damage: ready, projectile: Some(id) });
                }
            } else {
                let had_projectile = self.combat_system.remove_projectile(id);
                if self.spawn_identity_matches(id, birth.0, birth.1) {
                    self.destroy_object_with_effects(id, effects)?;
                }
                if had_projectile || !valid {
                    return Err(generals_sim::GameLogicError::Configuration(format!(
                        "Could not launch projectile {projectile_name}"
                    )));
                }
            }
        }
        Ok(MaterializedShot { damage: ready, projectile: None })
    }

    pub(in crate::game_logic) fn apply_owned_projectileless_delayed_damage(&mut self) -> generals_sim::GameLogicResult<()> {
        self.apply_owned_projectileless_delayed_damage_with_effects(&mut Default::default())
    }

    pub(in crate::game_logic) fn apply_owned_projectileless_delayed_damage_with_effects(
        &mut self,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        // Weapon.cpp:1589-1604 — the original walks m_weaponDDI by iterator,
        // erasing each due entry only after dealDamageInternal returns. A
        // Body callback (e.g. TransitionDamageFX firing a retaliation weapon)
        // appends to the same installed queue and is still visited by this
        // walk. Entries remaining after an error also stay queued rather
        // than being discarded with an eagerly extracted batch.
        let limit = self.combat_system.historic_damage_limit();
        let mut cursor = 0;
        while let Some(shot) = self.combat_system.take_due_projectileless_shot(self.frame, &mut cursor) {
            let events = self.prepare_owned_projectileless_impact(&shot, limit);
            for event in events {
                self.apply_owned_combat_damage_with_effects(&event, effects)?;
            }
        }
        Ok(())
    }

    /// Host-only owner: CombatSystem remains installed through every callback.
    pub(in crate::game_logic) fn update_owned_projectile_impacts(
        &mut self,
        dt: f32,
    ) -> generals_sim::GameLogicResult<Vec<ObjectId>> {
        self.update_owned_projectile_impacts_with_effects(dt, &mut Default::default())
    }

    pub(in crate::game_logic) fn update_owned_projectile_impacts_with_effects(
        &mut self,
        dt: f32,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<Vec<ObjectId>> {
        self.update_travel_contacts(dt, effects, &Default::default())
    }

    pub(in crate::game_logic) fn update_travel_contacts(
        &mut self,
        dt: f32,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
        travel: &super::super::world_tick::FrameTravel,
    ) -> generals_sim::GameLogicResult<Vec<ObjectId>> {
        let ids = self.combat_system.projectile_update_ids();
        let limit = self.combat_system.historic_damage_limit();
        let mut retired = Vec::new();
        let mut error = None;
        for id in ids {
            let birth = self.combat_system.get_projectiles().get(&id)
                .and_then(|shot| shot.projectile_actor_birth);
            let (retirement, result) = self.resolve_owned_projectile_callback(
                id, crate::game_logic::combat::ProjectileCallback::Update(dt), limit, effects, travel,
            );
            if let Some(actor) = retirement {
                retired.push((id, birth, actor));
            }
            if let Err(callback_error) = result {
                error = Some(callback_error);
                break;
            }
        }
        // Terminal effects can already have run when a callback fails. Finish
        // retirement at the batch boundary so a retry cannot replay them.
        // A callback can replace an ID, so retire only the selected incarnation.
        for &(id, birth, actor) in &retired {
            if let Err(destroy_error) = self.finish_owned_projectile_retirement(id, birth, actor, effects) {
                error.get_or_insert(destroy_error);
            }
        }
        if let Some(error) = error {
            return Err(error);
        }
        Ok(retired.into_iter().map(|(id, _, _)| id).collect())
    }

    fn finish_owned_projectile_retirement(
        &mut self,
        id: ObjectId,
        birth: Option<(u64, u64)>,
        retirement: RetiredProjectileActor,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        if self.combat_system.retire_projectile_incarnation(id, birth) {
            if matches!(retirement, RetiredProjectileActor::Destroy)
                && let Some((generation, epoch)) = birth
                && self.spawn_identity_matches(id, generation, epoch)
            {
                self.destroy_object_with_effects(id, effects)?;
            }
        }
        Ok(())
    }

    /// PhysicsUpdate.cpp:1141–1149 gives the projectile its contact before bounce.
    pub(in crate::game_logic) fn try_owned_projectile_contact(
        &mut self,
        projectile: ObjectId,
        other: ObjectId,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<bool> {
        let Some(shot) = self.combat_system.get_projectiles().get(&projectile) else {
            return Ok(false);
        };
        let Some(birth) = shot.projectile_actor_birth else {
            return Ok(false);
        };
        if !self.spawn_identity_matches(projectile, birth.0, birth.1) {
            return Ok(false);
        }
        let objects = self.objects.read();
        let actor = objects.lookup(&projectile).expect("validated projectile actor");
        // Object::onCollide reaches the flight through its PhysicsBehavior.
        let has_physics = shot.missile_motion.is_some()
            || self.projectile_definitions.get(&shot.projectile_object_name)
                .is_some_and(|profile| profile.behaviors.iter().any(|module| module.physics.is_some()));
        if !has_physics || actor.status.no_collisions || !crate::game_logic::combat::accepts_owned_projectile_contact(
            shot,
            objects.with_players(&self.players).with_team_factory(&self.team_factory),
            other,
            self.frame,
        ) {
            return Ok(true);
        }
        let dumb = shot.is_dumb_flight();
        let (retired, result) = self.resolve_owned_projectile_callback(
            projectile,
            crate::game_logic::combat::ProjectileCallback::ObjectContact {
                target: other,
                pose: actor.get_position(),
                fraction: 1.,
            },
            self.combat_system.historic_damage_limit(),
            effects,
            &Default::default(),
        );
        if let Some(retirement) = retired {
            if dumb && self.spawn_identity_matches(projectile, birth.0, birth.1) {
                self.objects.get_mut(&projectile).expect("validated projectile actor").status.no_collisions = true;
            }
            let cleanup = self.finish_owned_projectile_retirement(projectile, Some(birth), retirement, effects);
            result.and(cleanup)?;
        } else {
            result?;
        }
        Ok(true)
    }

    /// Leave endpoint overlaps to the ordinary partition callback. Sweep
    /// intervening space using the same hulls and tick as moving units.
    fn find_registered_projectile_swept_tunnel_contact(
        &self,
        id: ObjectId,
        travel: &super::super::world_tick::FrameTravel,
    ) -> Option<(f32, ObjectId, glam::Vec3)> {
        let shot = self.combat_system.get_projectiles().get(&id)?;
        let birth = shot.projectile_actor_birth?;
        if !self.spawn_identity_matches(id, birth.0, birth.1)
            || !shot.is_warhead_armed()
            || shot.missile_drawable_hidden()
        {
            return None;
        }
        let prev = shot.previous_position?;
        let curr = shot.position;
        let actor = self.objects.lookup(&id)?;
        if actor.status.no_collisions || actor.is_kind_of(KindOf::NoCollide) {
            return None;
        }
        let has_physics = shot.missile_motion.is_some()
            || self
                .projectile_definitions
                .get(&shot.projectile_object_name)
                .is_some_and(|profile| profile.behaviors.iter().any(|module| module.physics.is_some()));
        if !has_physics {
            return None;
        }

        let (geom_a, angle_a) = super::super::world_tick::host_object_collide_geom(actor);
        let pad = geom_a.get_bounding_circle_radius().max(1.) + 16. + travel.reach;
        let min_x = prev.x.min(curr.x) - pad;
        let max_x = prev.x.max(curr.x) + pad;
        let min_z = prev.z.min(curr.z) - pad;
        let max_z = prev.z.max(curr.z) + pad;
        let objects_view = self
            .objects
            .read()
            .with_players(&self.players)
            .with_team_factory(&self.team_factory);
        let mut best: Option<(f32, ObjectId, glam::Vec3)> = None;

        self.partition_manager
            .for_each_in_xz_aabb(min_x, max_x, min_z, max_z, |raw_id| {
                let other_id = ObjectId(raw_id);
                if other_id == id || other_id == shot.shooter_id {
                    return;
                }
                let Some(other) = self.objects.lookup(&other_id) else {
                    return;
                };
                if !other.is_alive()
                    || other.status.no_collisions
                    || other.is_kind_of(KindOf::NoCollide)
                {
                    return;
                }
                if other.contained_by.is_some() || self.frame < other.ignore_collisions_until_frame {
                    return;
                }
                let Some(t) = travel.crossing(actor, prev, curr, other) else { return };
                // Let normal PartitionManager handle contacts that already overlap at `curr`.
                if super::super::world_tick::host_geom_collides_at_pos(
                    curr, geom_a, angle_a, other,
                )
                .is_some()
                {
                    return;
                }
                if !crate::game_logic::combat::accepts_owned_projectile_contact(
                    shot,
                    objects_view,
                    other_id,
                    self.frame,
                ) {
                    return;
                }
                if best.is_none_or(|(time, old, _)| {
                    t < time - 1e-5 || ((t - time).abs() <= 1e-5 && other_id.0 < old.0)
                }) {
                    best = Some((t, other_id, prev.lerp(curr, t)));
                }
            });

        best
    }

    /// C++ DumbProjectileBehavior.cpp:463-494 / MissileAIUpdate.cpp:321-350.
    /// Containment-order victims re-check `isEffectivelyDead`/kindof at their
    /// own iteration step, the launcher scores each kill before the victim
    /// enters the owned Object::kill pipeline (invalid source,
    /// UNRESISTABLE/NORMAL, max-health amount), then the building-center FX
    /// plays once numKilled > 0. DumbProjectileBehavior.cpp:488 records the
    /// academy stat through the projectile's controlling player;
    /// MissileAIUpdate.cpp:341-349 deliberately omits it. Retail does not eject
    /// the corpses here: GarrisonContain.cpp:885-917 sweeps effectively-dead
    /// occupants from the contain list in the building's own update.
    fn execute_garrison_hit_kill_plan_with_effects(
        &mut self,
        plan: &crate::game_logic::weapon_bootstrap::GarrisonHitKillPlan,
        projectile_id: ObjectId,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        let launcher_present = self.objects.get(&plan.launcher_id).is_some();
        let mut num_killed = 0usize;
        for occupant_id in plan.occupants.iter().copied() {
            if num_killed >= plan.kill_count {
                break;
            }
            let eligible = self
                .objects
                .get(&occupant_id)
                .is_some_and(|occupant| plan.admits(occupant));
            if !eligible {
                continue;
            }
            // C++ lines 475-478/333-336: scoreTheKill immediately before
            // victim->kill() for each victim, only when the launcher object
            // still exists; kills proceed regardless.
            if launcher_present {
                self.score_the_kill_experience_with_effects_and_interpreter(
                    plan.launcher_id,
                    occupant_id,
                    None,
                    effects,
                )?;
            }
            self.apply_owned_kill_with_effects(
                occupant_id,
                crate::game_logic::combat::DamageType::Unresistable,
                crate::game_logic::host_usa_pilot::HostDeathType::Normal,
                effects,
            )?;
            num_killed += 1;
        }
        if num_killed == 0 {
            return Ok(());
        }
        // C++ line 486/344: FXList::doFXObj at the building, not the grenade.
        if !plan.fx_name.is_empty() {
            self.dispatch_fx_list_at_host_object_with_effects(
                &plan.fx_name,
                plan.container_id,
                None,
                effects,
            );
        }
        if plan.dumb_flavor {
            // C++ line 488: getObject()->getControllingPlayer() — the projectile
            // object's controlling player. The actor carries the launcher team
            // captured at spawn; source_owner_player_id is the same fact for
            // fixture shots without a registered actor.
            let owner_pid = self
                .objects
                .get(&projectile_id)
                .and_then(|actor| actor.owner_player_id)
                .or_else(|| {
                    self.combat_system
                        .get_projectiles()
                        .get(&projectile_id)
                        .and_then(|shot| shot.source_owner_player_id)
                });
            if let Some(pid) = owner_pid
                && let Some(player) = self.players.get_mut(&pid)
            {
                player.academy_stats.record_cleared_garrisoned_building();
            }
        }
        Ok(())
    }

    /// One callback without holding the projectile arena across Body or OCL.
    /// The retirement decision is final even if an effect fails.
    fn resolve_owned_projectile_callback(
        &mut self,
        id: ObjectId,
        callback: crate::game_logic::combat::ProjectileCallback,
        historic_damage_limit: u32,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
        travel: &super::super::world_tick::FrameTravel,
    ) -> (Option<RetiredProjectileActor>, generals_sim::GameLogicResult<()>) {
        let projectile = self.combat_system.get_projectiles().get(&id);
        let birth = projectile.and_then(|projectile| projectile.projectile_actor_birth);
        let detonate_calls_kill = projectile.is_some_and(|projectile| projectile.detonate_calls_kill());
        let projectile_is_dumb = projectile.is_some_and(|p| p.missile_motion.is_none());
        let missile_calls_on_die = projectile
            .is_some_and(|p| p.missile_motion.is_some() && p.die_on_detonate);
        let self_damage_on_detonation = detonate_calls_kill || missile_calls_on_die;
        // MissileAIUpdate.cpp:413-430 owns the KILL_SELF retirement choice in
        // the flight lifecycle, independent of launch kinematics. Main executes
        // only the resulting Object::kill/destroy effect.
        let kill_at_missile_retirement = projectile.is_some_and(|projectile| {
            matches!(
                projectile.missile_kill_self_retirement_action(),
                Some(generals_sim::combat::projectile::MissileKillSelfRetirementAction::KillWithNormalDeath)
            )
        });
        if let Some(birth) = birth {
            if !self.spawn_identity_matches(id, birth.0, birth.1) {
                return (Some(RetiredProjectileActor::Destroy), Ok(()));
            }
            if detonate_calls_kill && self.objects[&id].status.effectively_dead {
                return (Some(RetiredProjectileActor::KeepAfterDeath), Ok(()));
            }
        }
        // Weapon.cpp:1504-1508 and 1797-1816 compute the detonation
        // weapon's bonus from the projectile's live conditions OR the
        // launcher conditions captured by its flight module at launch.
        let projectile_bonus = self.combat_system.get_projectiles().get(&id).and_then(|shot| {
            let mask = shot.launcher_bonus_mask | shot.projectile_bonus_mask;
            if shot.computed_bonus_mask == Some(mask) {
                return None;
            }
            let definition = self.weapon_definitions.as_ref()?
                .get(&shot.historic_weapon_key.to_ascii_lowercase())?;
            // Launch/detonation capture already ORed the projectile and launcher
            // masks, so this is the composed Weapon.cpp:1800-1810 mask. The
            // remaining ordering decision (GameData set then weapon ExtraBonus)
            // belongs to sim at Weapon.cpp:1812-1816.
            let flags = generals_sim::weapon::WeaponBonusConditionFlags::from_bits(mask);
            let bonus = generals_sim::weapon::compute_weapon_bonus_from_composed_flags(
                flags,
                Some(&self.solo_weapon_bonus_set),
                definition.extra_bonus.as_ref(),
            );
            Some((
                mask,
                definition.get_primary_damage(&bonus),
                definition.get_secondary_damage(&bonus),
                definition.get_primary_damage_radius(&bonus),
                definition.get_secondary_damage_radius(&bonus),
            ))
        });
        if let Some((mask, primary, secondary, primary_radius, secondary_radius)) = projectile_bonus {
            if let Some(shot) = self.combat_system.projectile_mut(id) {
                shot.damage = primary;
                shot.secondary_damage = secondary;
                shot.explosion_radius = primary_radius;
                shot.secondary_damage_radius = secondary_radius;
                shot.computed_bonus_mask = Some(mask);
            }
        }
        #[cfg(feature = "game_client")]
        let player = self.local_player_id();
        let terrain = crate::game_logic::game_logic::FlightTerrainView {
            logical: Some(self.world_services.terrain().as_ref()),
            grid: &self.pathfinding_system.grid,
            terrain: self.terrain.as_ref(),
        };
        #[cfg(feature = "game_client")]
        let impact = {
            let shroud = self.world_services.shroud();
            let fx_operation_environment = self.observe_object_fx_environment();
            Self::with_object_fx_services(
                &mut self.session_view,
                &mut self.queued_audio_events,
                player,
                shroud,
                effects,
                &fx_operation_environment,
                self.world_services.terrain(),
                &self.pathfinding_system.grid,
                &self.logic_random,
                |view| {
                    self.combat_system.prepare_projectile_impact_with_runtime_garrison_mode(
                        id,
                        callback,
                        &mut self.objects,
                        Some(&mut self.countermeasures),
                        self.frame,
                        Some(&terrain),
                        Some(&mut self.partition_manager),
                        &mut self.ownership_events,
                        historic_damage_limit,
                        self.receiving_object_definitions.as_ref(),
                        true,
                        view,
                    )
                },
            )
        };
        #[cfg(not(feature = "game_client"))]
        let impact = self.combat_system.prepare_projectile_impact_with_runtime_garrison_mode(
            id,
            callback,
            &mut self.objects,
            Some(&mut self.countermeasures),
            self.frame,
            Some(&terrain),
            Some(&mut self.partition_manager),
            &mut self.ownership_events,
            historic_damage_limit,
            self.receiving_object_definitions.as_ref(),
            true,
            &mut (),
        );

        if (self_damage_on_detonation || projectile_is_dumb)
            && let Some((generation, epoch)) = birth
            && self.spawn_identity_matches(id, generation, epoch)
        {
            if let Some(projectile) = self.combat_system.get_projectiles().get(&id) {
                let actor = self.objects.get_mut(&id).expect("validated projectile birth");
                let position = impact.detonation_pose.unwrap_or(projectile.position);
                if let Some(transform) = projectile.dumb_flight_transform(position) {
                    if actor.get_transform_matrix() != transform {
                        actor.set_transform_matrix_with_partition_owner(
                            transform, self.frame, effects, &mut self.partition_manager,
                        );
                    }
                } else if actor.get_position() != position {
                    actor.set_position_with_partition_owner(
                        position, self.frame, effects, &mut self.partition_manager,
                    );
                }
                if projectile_is_dumb {
                    self.set_owned_pathfinder_layer(id, projectile.flight_runtime.layer);
                }
            }
        }
        if matches!(
            callback,
            crate::game_logic::combat::ProjectileCallback::Update(_)
        ) && impact.detonation_pose.is_none()
            && impact.retired.is_empty()
            && impact.garrison_hit_kill.is_none()
            && let Some((fraction, target, hit_pos)) = self.find_registered_projectile_swept_tunnel_contact(id, travel)
        {
            if let Some((generation, epoch)) = birth
                && self.spawn_identity_matches(id, generation, epoch)
            {
                let actor = self.objects.get_mut(&id).expect("validated projectile birth");
                actor.set_position_with_partition_owner(
                    hit_pos,
                    self.frame,
                    effects,
                    &mut self.partition_manager,
                );
            }
            let (tunnel_retirement, tunnel_result) = self.resolve_owned_projectile_callback(
                id,
                crate::game_logic::combat::ProjectileCallback::ObjectContact {
                    target,
                    pose: hit_pos,
                    fraction,
                },
                historic_damage_limit,
                effects,
                travel,
            );
            if projectile_is_dumb
                && tunnel_retirement.is_some()
                && let Some((generation, epoch)) = birth
                && self.spawn_identity_matches(id, generation, epoch)
            {
                self.objects
                    .get_mut(&id)
                    .expect("validated projectile birth")
                    .status
                    .no_collisions = true;
            }
            return (tunnel_retirement, tunnel_result);
        }

        let mut retirement = impact.retired.contains(&id).then_some(RetiredProjectileActor::Destroy);
        // Weapon::handleProjectileDetonation runs FX/OCL and Body damage first.
        // The flight behavior then submits DEATH_DETONATED to its own Body.
        let epoch = self.visual_world_epoch;
        let artillery = impact.detonation_pose.and_then(|position| {
            self.special_power_strikes.artillery_strike_for_projectile(id)
                .map(|strike| (strike, position))
        });
        // C++ DumbProjectileBehavior.cpp:463-494 / MissileAIUpdate.cpp:321-350:
        // victim scoreTheKill + kill() interleaved in containment order, then
        // the building-center FX, then (dumb only) the academy stat. This runs
        // in place of the normal detonation the plan already suppressed.
        let garrison_result = if let Some(plan) = &impact.garrison_hit_kill {
            self.execute_garrison_hit_kill_plan_with_effects(plan, id, effects)
        } else {
            Ok(())
        };
        let flushed = match garrison_result {
            Ok(()) => self.flush_projectile_impact_fx_with_effects(effects),
            Err(error) => Err(error),
        };
        let result = flushed.and_then(|()| {
            let mut artillery_damage = AppliedCombatDamage::default();
            for mut event in impact.damage {
                if artillery.is_some() {
                    // DeliverPayload calls projectileFireAtObjectOrPosition without
                    // setting launcher ID. The shell still supplies the radius source.
                    use crate::game_logic::combat::DamageEvent;
                    match &mut event {
                        DamageEvent::Direct { shooter_id, .. } | DamageEvent::Area { shooter_id, .. } => {
                            *shooter_id = ObjectId(generals_game_domain::primitives::INVALID_ID);
                        }
                    }
                }
                // Damage and impulse must see the same instant as the collision.
                // Never rewind live objects or change callback/registration order.
                let applied = match (&event, callback) {
                    (crate::game_logic::combat::DamageEvent::Area { .. },
                     crate::game_logic::combat::ProjectileCallback::ObjectContact { fraction, .. })
                        if fraction < 1. => self.apply_owned_area_damage_with_effects(
                            &event, effects, |o| travel.position_at(o, fraction),
                        )?,
                    _ => self.apply_owned_combat_damage_with_effects(&event, effects)?,
                };
                if artillery.is_some() {
                    artillery_damage.damage += applied.damage;
                    artillery_damage.hits += applied.hits;
                    artillery_damage.destroyed += applied.destroyed;
                }
            }
            if let Some((strike, position)) = artillery {
                self.artillery_barrage_flight_reg.record_impact();
                self.special_power_strikes.record_impact_wave(
                    strike, artillery_damage.damage, artillery_damage.hits,
                    artillery_damage.destroyed, 1, false, &[position],
                );
            }
            if let Some(death) = impact.virtual_death {
                self.dispatch_virtual_projectile_death(death, epoch, effects)?;
            }
            if impact.detonation_pose.is_some()
                && let Some((generation, epoch)) = birth
                && self.spawn_identity_matches(id, generation, epoch)
            {
                if detonate_calls_kill {
                    retirement = Some(RetiredProjectileActor::KeepAfterDeath);
                }
                self.apply_projectile_actor_detonation(
                    id, (generation, epoch), self_damage_on_detonation, effects,
                )?;
                if !self.spawn_identity_matches(id, generation, epoch) {
                    retirement = Some(RetiredProjectileActor::KeepAfterDeath);
                }
            }
            // MissileAIUpdate::doKillSelfState — an authored DetonateCallsKill
            // retirement chooses Object::kill (forced NORMAL death) instead of
            // destroy so the actor's Die modules own corpse/removal. This is
            // distinct from the detonation-time DEATH_DETONATED self-hit.
            if kill_at_missile_retirement
                && matches!(retirement, Some(RetiredProjectileActor::Destroy))
                && let Some((generation, epoch)) = birth
                && self.spawn_identity_matches(id, generation, epoch)
            {
                retirement = Some(RetiredProjectileActor::KeepAfterDeath);
                let maximum = self.objects[&id].health.maximum;
                self.apply_owned_damage_with_effects(
                    id,
                    maximum,
                    None,
                    crate::game_logic::combat::DamageType::Unresistable,
                    crate::game_logic::host_usa_pilot::HostDeathType::Normal,
                    None,
                    &DamageHitContext::for_kill(),
                    effects,
                )?;
            }
            Ok(())
        });
        (retirement, result)
    }

    fn apply_projectile_actor_detonation(
        &mut self,
        id: ObjectId,
        birth: (u64, u64),
        self_damage: bool,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        use crate::game_logic::combat::DamageType;
        use crate::game_logic::host_usa_pilot::HostDeathType;

        let result = if self_damage {
            let maximum = self.objects[&id].health.maximum;
            self.apply_owned_damage_with_effects(
                id, maximum, None, DamageType::Unresistable, HostDeathType::Detonated,
                None, &DamageHitContext::default(), effects,
            ).map(|_| ())
        } else {
            Ok(())
        };
        // MissileAIUpdate::detonate hides its Drawable even when the weapon
        // leaves the actor alive for the contrail during KILL_SELF.
        if self.spawn_identity_matches(id, birth.0, birth.1) {
            self.objects.get_mut(&id).expect("receiving projectile birth").set_drawable_hidden(true);
        }
        result
    }

    fn apply_owned_combat_damage_with_effects(
        &mut self,
        event: &crate::game_logic::combat::DamageEvent,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<AppliedCombatDamage> {
        use crate::game_logic::combat::DamageEvent;
        if let DamageEvent::Direct {
            target_id,
            damage,
            damage_type,
            death_type,
            shooter_id,
            damage_status_type,
            ..
        } = *event
        {
            let context = DamageHitContext::new(self.objects.get(&shooter_id), None, damage_type)
                .with_damage_status(damage_status_type);
            let before = self
                .objects
                .get(&target_id)
                .map(|o| o.health.current)
                .unwrap_or(0.0);
            if let Some(result) = self.apply_owned_damage_with_effects(
                target_id,
                damage,
                (shooter_id.0 != generals_game_domain::primitives::INVALID_ID).then_some(shooter_id),
                damage_type,
                death_type,
                None,
                &context,
                effects,
            )? {
                // Preserve excluded special-body deferred death fallback. Ordinary
                // owned deaths have already set on_die_started and are never queued twice.
                if let Some(from) = self.objects.get(&shooter_id).map(Object::get_position) {
                    self.note_section_damage(target_id, from, result.hp_lost);
                }
                if let Some(target) = self.objects.get(&target_id) {
                    self.combat_system.note_kill_for_on_die(
                        target_id,
                        before,
                        result.destroyed,
                        target.health.is_alive(),
                        target.status.on_die_started,
                    );
                }
                self.combat_system.queue_under_attack_if_dealt(
                    target_id,
                    damage_type,
                    result.actual_damage_dealt,
                );
                // Intended-only residual (PrimaryDamageRadius 0): count each
                // victim a Helix's Direct shot actually damaged, never asserted
                // at discharge time.
                if result.hp_lost > 0.0
                    && self
                        .objects
                        .get(&shooter_id)
                        .map(|shooter| shooter.is_helix_transport)
                        .unwrap_or(false)
                {
                    self.helix_minigun_residual_units_hit =
                        self.helix_minigun_residual_units_hit.saturating_add(1);
                }
                if result.destroyed {
                    log::debug!(
                        "Projectile destroyed object {} (damage: {:.1}, type: {:?})",
                        target_id,
                        damage,
                        damage_type
                    );
                }
                let mut applied = AppliedCombatDamage::default();
                applied.record(&result);
                Ok(applied)
            } else {
                Ok(AppliedCombatDamage::default())
            }
        } else {
            self.apply_owned_area_damage_with_effects(event, effects, Object::get_position)
        }
    }
}

#[derive(Default)]
struct AppliedCombatDamage {
    damage: f32,
    hits: u32,
    destroyed: u32,
}

impl AppliedCombatDamage {
    fn record(&mut self, result: &OwnedDamageResult) {
        self.damage += result.hp_lost;
        self.hits += u32::from(result.hp_lost > 0.0);
        self.destroyed += u32::from(result.destroyed);
    }
}

impl GameLogic {
    fn apply_owned_area_damage_with_effects(
        &mut self,
        event: &crate::game_logic::combat::DamageEvent,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
        position_at_contact: impl Fn(&Object) -> glam::Vec3,
    ) -> generals_sim::GameLogicResult<AppliedCombatDamage> {
        use crate::game_logic::combat::{AreaDamage, DamageEvent};
        let DamageEvent::Area {
            shooter_id,
            radius,
            damage_type,
            death_type,
            shooter_owner_player_id,
            damage_status_type,
            ..
        } = event
        else {
            return Ok(AppliedCombatDamage::default());
        };
        // Weapon.cpp:1434 — mask from the live source (projectile controller
        // for moving detonations) before sourceID may become the launcher.
        let source_player_mask = shooter_owner_player_id
            .map(|pid| 1u32 << pid.min(31))
            .unwrap_or(0);
        let area = AreaDamage::new(event, self.objects.read()).expect("Area event");
        let candidates = area.candidates(self.objects.read(), position_at_contact);
        let pressure = if self.motion_rules.enhanced() { area.pressure_radius() } else { None };
        #[cfg(feature = "game_client")]
        if let Some(reach) = pressure
            && let Some(terrain) = effects.terrain.as_deref_mut().and_then(|t| t.track_terrain())
        {
            self.apply_terrain_tree_pressure(&area, reach, terrain.tree_buffer_mut());
        }
        let mut applied = AppliedCombatDamage::default();
        let reached: Vec<ObjectId> = candidates.iter().map(|c| c.0).collect();
        for (victim_id, distance_squared, contact_pos) in candidates {
            let Some(victim) = self.objects.get(&victim_id) else {
                continue;
            };
            if let Some(reach) = pressure
                && victim.is_kind_of(crate::game_logic::KindOf::Shrubbery)
                && !victim.is_kind_of(crate::game_logic::KindOf::Structure)
                && !victim.is_kind_of(crate::game_logic::KindOf::Vehicle)
                && victim.contained_by.is_none() && victim.is_alive()
                && (victim.topple_data.is_some()
                    || crate::game_logic::host_topple::is_topple_capable_template(&victim.template_name))
            {
                // A passive tree breaks at the roots instead of disappearing
                // on an HP kill. A second hit cannot reset an ongoing fall.
                if victim.topple_data.as_ref().is_none_or(|t| t.is_able_to_be_toppled())
                    && let Some(speed) = area.tree_speed(
                        self, contact_pos, Some(victim_id),
                        &victim.physical_profile(self.ground_surface.as_ref(), self.frame),
                        distance_squared.sqrt(), reach,
                    )
                {
                    self.topple_away_from_with_effects(victim_id, area.origin(), speed, effects)?;
                }
                continue;
            }
            let Some((mut damage, mut shock)) = area.impact(
                victim_id,
                victim,
                distance_squared,
                contact_pos,
                &self.players,
                &self.team_factory,
                &self.templates,
            ) else {
                continue;
            };
            if self.motion_rules.enhanced() {
                // Enhanced: an intact building between blast and body soaks most of it.
                let exposure = self.blast_exposure(area.origin(), *radius, victim, *shooter_id);
                if exposure < 1. {
                    damage *= exposure;
                    shock = shock.map(|f| f * exposure);
                }
            }
            let before = victim.health.current;
            // Weapon.cpp:1470 attempts every admitted victim, including a
            // zero-damage hit. ActiveBody/Object decide whether that input has
            // no health effect while preserving DamageFX and object callbacks.
            let context = DamageHitContext::new(self.objects.get(shooter_id), None, *damage_type)
                .with_damage_status(*damage_status_type)
                .with_shock_wave_force(shock)
                .with_source_player_mask(source_player_mask);
            let result = self.apply_owned_damage_with_effects(
                victim_id,
                damage,
                (shooter_id.0 != generals_game_domain::primitives::INVALID_ID).then_some(*shooter_id),
                *damage_type,
                *death_type,
                None,
                &context,
                effects,
            )?;
            // C++ Object.cpp:1794–1860: body (including XP/onDie/FX), shock,
            // then under-attack accounting. No victim borrow crosses completion.
            if let Some(victim) = self.objects.get_mut(&victim_id) {
                if let Some(result) = &result {
                    self.combat_system.note_kill_for_on_die(
                        victim_id,
                        before,
                        result.destroyed,
                        victim.health.is_alive(),
                        victim.status.on_die_started,
                    );
                }
                if let Some(force) = shock {
                    let _ = victim.apply_shock_wave_impulse_with_operation(
                        force,
                        self.frame,
                        &mut effects.reborrow_for_world(&mut self.partition_manager, &self.host_trigger_world, &self.team_factory),
                    );
                }
            }
            if let Some(result) = result {
                if let DamageEvent::Area { position, .. } = event {
                    self.note_section_damage(victim_id, *position, result.hp_lost);
                }
                applied.record(&result);
                self.combat_system.queue_under_attack_if_dealt(
                    victim_id,
                    *damage_type,
                    result.actual_damage_dealt,
                );
            }
        }
        if self.motion_rules.enhanced() {
            self.apply_near_miss_shock(event, &reached, effects);
        }
        Ok(applied)
    }

    /// Enhanced: infantry just outside the authored reach of a shock-wave
    /// weapon still feel it. They take the original shock toss (stun, flail,
    /// get up) at a strength that fades to nothing at 1.75x the reach. No
    /// damage, and only for weapons that author a shock wave at all.
    fn apply_near_miss_shock(
        &mut self,
        event: &crate::game_logic::combat::DamageEvent,
        reached: &[ObjectId],
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) {
        use crate::game_logic::combat::DamageEvent;
        let DamageEvent::Area {
            position,
            radius,
            secondary_radius,
            shock_wave_amount,
            shock_wave_radius,
            ..
        } = event
        else {
            return;
        };
        let Some((inner, ring)) = near_miss_ring(*radius, *secondary_radius, *shock_wave_amount, *shock_wave_radius)
        else {
            return;
        };
        let mut shaken: Vec<(ObjectId, glam::Vec3)> = self
            .objects
            .read()
            .registered()
            .filter(|(id, o)| {
                o.is_alive()
                    && o.is_kind_of(crate::game_logic::KindOf::Infantry)
                    && o.contained_by.is_none()
                    && !o.status.airborne_target
                    && !reached.contains(id)
            })
            .filter_map(|(id, o)| {
                let away = (o.get_position() - *position).with_y(0.);
                let d = away.length();
                (d >= inner && d < ring && d > 0.).then(|| {
                    let strength = *shock_wave_amount * 0.35 * (1. - (d - inner) / (ring - inner));
                    // Object.cpp:1811-1822 shape: outward push plus equal lift.
                    let push = away / d * strength;
                    (*id, push.with_y(push.length()))
                })
            })
            .collect();
        shaken.sort_by_key(|(id, _)| *id);
        for (id, force) in shaken {
            if let Some(victim) = self.objects.get_mut(&id) {
                let _ = victim.apply_shock_wave_impulse_with_operation(
                    force,
                    self.frame,
                    &mut effects.reborrow_for_world(&mut self.partition_manager, &self.host_trigger_world, &self.team_factory),
                );
            }
        }
    }
}

/// Inner and outer distance of the Enhanced near-miss ring, or `None` when
/// the weapon authors no shock wave.
fn near_miss_ring(radius: f32, secondary: f32, amount: f32, shock_radius: f32) -> Option<(f32, f32)> {
    let inner = radius.max(secondary).max(shock_radius);
    (amount > 0. && shock_radius > 0. && inner > 0.).then_some((inner, inner * 1.75))
}

#[cfg(test)]
#[path = "repulsor_owner_tests.rs"]
mod repulsor_owner_tests;

#[cfg(test)]
#[path = "repulsor_fx_order_tests.rs"]
mod repulsor_fx_order_tests;

#[cfg(test)]
#[path = "sniper_academy_owner_tests.rs"]
mod sniper_academy_owner_tests;

#[cfg(test)]
#[path = "rider_kill_pilot_transition_owner_tests.rs"]
mod rider_kill_pilot_transition_owner_tests;

#[cfg(all(test, feature = "game_client"))]
#[path = "early_native_body_tests.rs"]
mod early_native_body_tests;
