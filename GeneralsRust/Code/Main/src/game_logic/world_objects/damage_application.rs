//! C++ ActiveBody.cpp:646–653: score, onDie, fresh source lookup, DamageFX.
//! This owner keeps both objects installed and finishes before the next hit.
use super::super::*;
use crate::game_logic::object::DamageHitContext;

mod body_fx_phases;
mod body_pipeline;
mod combat_damage;
#[path = "damage_callbacks.rs"]
mod damage_callbacks;
mod hive_damage;
mod kill_pilot;
#[cfg(test)]
#[path = "owned_shock_damage_tests.rs"]
mod owned_shock_damage_tests;
mod projectile_contacts;
mod projectile_materialization;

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

#[cfg(not(feature = "game_client"))]
fn headless_body_particle_update<'a>(
    source: Option<crate::game_logic::NativeSlaveSource>,
    pristine_bones: Option<&'a dyn crate::assets::pristine_bones::PristineBoneAssets>,
    particles: &'a mut crate::game_logic::combat_particles::CombatParticleHost,
    random: &'a mut game_engine::common::random_value::RandomState,
    player: Option<u32>,
    services: &'a std::sync::Arc<gamelogic::system::engine_stores::WorldServices>,
    frame: u32,
) -> crate::game_logic::body_particle_runtime::HeadlessBodyParticleUpdate<'a> {
    crate::game_logic::body_particle_runtime::HeadlessBodyParticleUpdate {
        source,
        pristine_bones,
        particles,
        random,
        player,
        services,
        frame,
    }
}

#[cfg(feature = "game_client")]
fn resolve_armor_or_body_fx_secondary<'a, 'b>(
    effect: &crate::game_logic::object::BodyStateFx,
    last_damage_source: Option<ObjectId>,
    source: Option<&'a crate::game_logic::host_transition_damage_fx::HostDamageFxVictim>,
    armor_source: Option<&'a crate::game_logic::host_transition_damage_fx::HostDamageFxVictim>,
    secondaries: &'b [Option<generals_presentation::fx::HostFxObjectPose>; 2],
) -> (
    Option<&'a crate::game_logic::host_transition_damage_fx::HostDamageFxVictim>,
    Option<&'b generals_presentation::fx::HostFxObjectPose>,
) {
    let is_armor = matches!(
        effect,
        crate::game_logic::object::BodyStateFx::ArmorDamage { .. }
    );
    let source = if is_armor { armor_source } else { source };
    let secondary_id = if is_armor {
        source.map(|source| ObjectId(source.id))
    } else {
        last_damage_source
    };
    let secondary = secondaries
        .iter()
        .flatten()
        .find(|pose| Some(ObjectId(pose.id)) == secondary_id);
    (source, secondary)
}

impl GameLogic {
    fn victim_matches_identity(
        &self,
        victim_id: ObjectId,
        victim_identity: &crate::assets::LiveDrawPlaybackIdentity,
    ) -> bool {
        self.objects
            .get(&victim_id)
            .is_some_and(|object| self.live_draw_playback_identity(object) == *victim_identity)
    }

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
        let Some(victim) = self.objects.get(&victim_id) else {
            return Ok(None);
        };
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
        Ok(self
            .apply_owned_damage_with_effects(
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
        let Some(victim) = self.objects.get(&victim_id) else {
            return Ok(None);
        };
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
