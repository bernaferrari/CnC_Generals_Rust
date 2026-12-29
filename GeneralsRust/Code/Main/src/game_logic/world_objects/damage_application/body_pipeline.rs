//! Core synchronous `ActiveBody::attemptDamage` pipeline orchestrator:
//! hive forwarding, body begin, slaver/kill-pilot/reaction/bridge/state
//! callbacks, kill XP, `onDie`, `DamageFX`, and finish.
use super::hive_damage::HiveDamageRoute;
use super::*;

use crate::game_logic::{
    ScriptPresentationEffects,
    combat::DamageType,
    host_transition_damage_fx::{HostDamageFxVictim, snapshot_damage_fx_source},
    object::{BodyHit, DamageApplication, OnDieInput},
};
use generals_sim::GameLogicResult;

/// Freeze the original receiver and HP change before callbacks can damage,
/// heal, remove or replace the object at the same numeric ID.
struct BodyChange {
    id: ObjectId,
    identity: crate::assets::LiveDrawPlaybackIdentity,
    position: glam::Vec3,
    before_hp: f32,
    hp_lost: f32,
    healed: bool,
    hit: BodyHit,
    application: DamageApplication,
}

impl GameLogic {
    pub(in crate::game_logic) fn resolve_body_damage(
        &mut self,
        victim_id: ObjectId,
        hit: BodyHit,
        context: &DamageHitContext,
        killer_team_override: Option<Team>,
        after_damage_fx: impl FnOnce(&mut Self, ObjectId),
        effects: &mut ScriptPresentationEffects<'_>,
    ) -> GameLogicResult<Option<OwnedDamageResult>> {
        let mut receiving_effects = effects.reborrow();
        if let Some(interpreter) = context.topple_interpreter() {
            receiving_effects.script_events = Some(interpreter);
        }
        let effects = &mut receiving_effects;

        // ActiveBody may retain the previous frame's attacker. Capture both
        // player identities before hive forwarding can reenter this world.
        let Some(victim) = self.objects.get(&victim_id) else {
            return Ok(None);
        };
        let previous_source = victim.condition.damage.last_damage_source;
        let sources = [hit.source, previous_source].map(|source| {
            let id = source?;
            Some((id, self.objects.get(&id)?))
        });
        let source_players = sources.map(|source| {
            let (id, object) = source?;
            Some((id, object.owner_player_id?))
        });
        let [incoming, previous] = sources.map(|source| source.map(|(_, object)| object));
        let context = context
            .clone()
            .with_last_damage_sources(incoming, previous)
            .with_neutral_player_id(
                self.roster
                    .players
                    .iter()
                    .filter_map(|(id, player)| player.is_reserved_neutral().then_some(*id))
                    .min(),
            );

        match self.hive_damage_route(victim, hit.source, hit.damage_type) {
            HiveDamageRoute::Parent => {}
            HiveDamageRoute::Absorb => return Ok(Some(OwnedDamageResult::default())),
            HiveDamageRoute::Forward { child, hp_before } => {
                let result = self.resolve_body_damage(
                    child,
                    hit,
                    &context,
                    killer_team_override,
                    after_damage_fx,
                    effects,
                )?;
                // A callback can retire the child. Never fall through to the parent hull.
                return Ok(Some(match result {
                    Some(result) => self.finish_hive_damage(
                        child,
                        hp_before,
                        result,
                        hit.damage_type,
                        &context,
                        effects,
                    ),
                    None => OwnedDamageResult::default(),
                }));
            }
        }

        let Some(mut change) = self.apply_body_hit(
            victim_id,
            hit,
            #[cfg(feature = "game_client")]
            previous_source,
            &source_players,
            &context,
            effects,
        )?
        else {
            return Ok(None);
        };

        let Some(killed) = self.run_body_hit_callbacks(&mut change, effects)? else {
            return Ok(None);
        };
        if killed
            && !self.score_and_dispatch_death(&change, killer_team_override, &context, effects)?
        {
            return Ok(None);
        }

        let application = change.application;
        let actual_damage_dealt = application.actual_damage_dealt().unwrap_or(0.0);
        let source = self.damage_fx_source(application.source_id());
        // onDie queued removal, so DamageFX still sees the original victim.
        let Some(destroyed) = self.dispatch_damage_fx_and_finish_phase(
            victim_id,
            application,
            source.as_ref(),
            after_damage_fx,
            effects,
        ) else {
            return Ok(None);
        };

        if destroyed
            && change.hp_lost > 0.0
            && self.rules.motion_rules.enhanced()
            && !context.is_kill()
        {
            self.apply_lethal_impact(victim_id, change.position, hit, &context, effects)?;
        }
        Ok(Some(OwnedDamageResult {
            destroyed,
            hp_lost: change.hp_lost,
            actual_damage_dealt,
        }))
    }

    // Source ownership and existence can change at every synchronous callback.
    fn damage_fx_source(&self, source: Option<ObjectId>) -> Option<HostDamageFxVictim> {
        self.objects.get(&source?).map(snapshot_damage_fx_source)
    }

    fn apply_body_hit(
        &mut self,
        victim_id: ObjectId,
        hit: BodyHit,
        #[cfg(feature = "game_client")] previous_source: Option<ObjectId>,
        source_players: &[Option<(ObjectId, u32)>; 2],
        context: &DamageHitContext,
        effects: &mut ScriptPresentationEffects<'_>,
    ) -> GameLogicResult<Option<BodyChange>> {
        let Some(victim) = self.objects.get(&victim_id) else {
            return Ok(None);
        };
        let before_hp = victim.active_body_ledger.health.current;
        let can_subdue_active_producer = hit.damage_type.is_subdual()
            && victim.producer_energy_on_disabled_edge().is_some()
            && !victim.has_disabled_type();
        let callback_player = self.local_player_id();
        #[cfg(feature = "game_client")]
        let begin_armor_source = self.damage_fx_source(hit.source);
        #[cfg(feature = "game_client")]
        let begin_secondaries = [hit.source, previous_source].map(|id| {
            id.and_then(|id| self.objects.get(&id)).map(|object| {
                Self::observe_host_fx_object(
                    object,
                    callback_player,
                    self.services.world_services.shroud(),
                )
            })
        });
        let Some(mut application) = self.begin_body_damage_phase(
            victim_id,
            hit,
            source_players,
            callback_player,
            context,
            #[cfg(feature = "game_client")]
            begin_armor_source.as_ref(),
            #[cfg(feature = "game_client")]
            &begin_secondaries,
            effects,
        ) else {
            return Ok(None);
        };
        // SpawnBehavior forwards the post-armor amount after the parent
        // borrow ends, only when its health actually fell.
        if self
            .objects
            .get(&victim_id)
            .is_some_and(|victim| victim.active_body_ledger.health.current < before_hp)
            && let Some(actual_damage) = application
                .actual_damage_dealt()
                .filter(|actual_damage| *actual_damage > 0.0)
        {
            self.apply_spawn_behavior_slaver_damage(victim_id, actual_damage);
        }
        if !self.resolve_kill_pilot_continuation(
            victim_id,
            &mut application,
            hit.frame,
            callback_player,
            source_players,
            #[cfg(feature = "game_client")]
            &begin_secondaries,
            effects,
        )? {
            return Ok(None);
        }
        let victim = self
            .objects
            .get(&victim_id)
            .ok_or(generals_sim::GameLogicError::InvalidObject(victim_id.0))?;
        let after_hp = victim.active_body_ledger.health.current;
        let change = BodyChange {
            id: victim_id,
            hit,
            application,
            before_hp,
            hp_lost: (before_hp - after_hp).max(0.0),
            healed: after_hp > before_hp,
            identity: self.live_draw_playback_identity(victim),
            position: victim.get_position(),
        };
        // Damage to the facade must be recorded before onDamage or onDie
        // can reenter the object and release debris.
        let subdued_producer = can_subdue_active_producer && victim.status.disabled.subdued;
        if change.hp_lost > 0.0
            && self.rules.motion_rules.enhanced()
            && !context.is_kill()
            && victim.is_kind_of(KindOf::Structure)
            && let Some(from) = context.blast.origin(change.position, || {
                Some(self.objects.get(&hit.source?)?.get_position())
            })
        {
            self.note_section_damage(
                victim_id,
                from,
                change.hp_lost,
                crate::game_logic::hit_cause::Cause::of(hit.damage_type),
            );
        }
        self.admit_object_drawable_deselection(victim_id);
        self.admit_host_radar_disabled_edges(victim_id);
        if subdued_producer {
            self.admit_owned_producer_energy_edge(victim_id, true);
        }
        Ok(Some(change))
    }

    // ActiveBody.cpp:585–600 and 824 run authored reactions before bridge,
    // state and death callbacks, and only for the matching HP change.
    fn run_body_reactions(
        &mut self,
        change: &BodyChange,
        effects: &mut ScriptPresentationEffects<'_>,
    ) -> GameLogicResult<bool> {
        let victim_id = change.id;
        let hit = change.hit;
        let healing = hit.damage_type == DamageType::Healing;
        if (healing && !change.healed) || (!healing && change.hp_lost == 0.0) {
            return Ok(false);
        }
        let actual_damage = change.application.actual_damage_dealt();
        let has_installed_reaction_weapons = self.objects.get(&victim_id).is_some_and(|object| {
            !object
                .abilities
                .powers
                .temporary_weapon_runtime
                .damaged
                .is_empty()
        });
        if let Some(ran) = self.run_authored_mine_and_weapon_damage_callbacks(
            victim_id,
            actual_damage.unwrap_or(change.hp_lost),
            hit.source,
            hit.damage_type,
            healing,
            effects,
        )? {
            return Ok(ran);
        }
        if !healing
            && has_installed_reaction_weapons
            && let Some(amount) = actual_damage
        {
            self.execute_temporary_weapon_on_damage_with_effects(
                victim_id,
                amount,
                hit.damage_type.to_store() as u32,
                effects,
            )?;
            return Ok(true);
        }
        Ok(false)
    }

    /// None means a callback retired the original victim.
    fn run_body_hit_callbacks(
        &mut self,
        change: &mut BodyChange,
        effects: &mut ScriptPresentationEffects<'_>,
    ) -> GameLogicResult<Option<bool>> {
        let victim_id = change.id;
        let reaction_callback_ran = self.run_body_reactions(change, effects)?;
        let application = &mut change.application;
        if reaction_callback_ran && !self.victim_matches_identity(victim_id, &change.identity) {
            return Ok(None);
        }
        let bridge_callbacks = application.bridge_callbacks();
        if let Some(callbacks) = bridge_callbacks {
            self.complete_owned_bridge_body_callbacks_with_effects(callbacks, effects)?;
            if !self.victim_matches_identity(victim_id, &change.identity) {
                return Ok(None);
            }
        }
        let callback_source = self.damage_fx_source(application.source_id());
        let Some(transition_callback_ran) = self.complete_body_state_callbacks_phase(
            victim_id,
            &change.identity,
            application,
            callback_source.as_ref(),
            effects,
        )?
        else {
            return Ok(None);
        };

        // Re-read health after synchronous callbacks. A minefield may have
        // restored its pad or deferred destruction until detonation completes.
        if !reaction_callback_ran && bridge_callbacks.is_none() && !transition_callback_ran {
            return Ok(Some(application.killed()));
        }
        let killed = if change.hit.damage_type == DamageType::Healing {
            application.killed()
        } else {
            change.before_hp > 0.0
                && self.objects.get(&victim_id).is_some_and(|object| {
                    object.active_body_ledger.health.current <= 0.0
                        && !object
                            .effects
                            .mine_data
                            .as_ref()
                            .is_some_and(|mine| mine.defers_lethal_body_destroy())
                })
        };
        application.set_killed_after_callbacks(killed);
        Ok(Some(killed))
    }

    fn score_and_dispatch_death(
        &mut self,
        change: &BodyChange,
        killer_team_override: Option<Team>,
        context: &DamageHitContext,
        effects: &mut ScriptPresentationEffects<'_>,
    ) -> GameLogicResult<bool> {
        let victim_id = change.id;
        let hit = change.hit;
        // InactiveBody calls onDie without scoring a kill.
        if !self
            .objects
            .get(&victim_id)
            .is_some_and(|object| object.is_inactive_body())
            && let Some(source) = hit.source
        {
            self.award_score_the_kill_experience_with_effects_and_interpreter(
                source,
                victim_id,
                context.topple_interpreter(),
                effects,
            )?;
        }
        // A promotion callback can replace the victim under the same ID.
        if !self.victim_matches_identity(victim_id, &change.identity) {
            return Ok(false);
        }
        let killer_team = killer_team_override.or_else(|| {
            hit.source
                .and_then(|id| self.objects.get(&id).map(|obj| obj.team))
        });
        self.mark_object_for_destruction_with_topple_with_effects(
            victim_id,
            killer_team,
            OnDieInput {
                source: hit.source,
                damage_type: hit.damage_type,
                death_type: hit.death_type,
                actual_damage_dealt: change
                    .application
                    .actual_damage_dealt()
                    .unwrap_or(change.hp_lost),
                actual_damage_clipped: change.hp_lost,
            },
            context.topple_interpreter(),
            effects,
        )?;

        Ok(true)
    }

    fn apply_lethal_impact(
        &mut self,
        victim_id: ObjectId,
        victim_position: glam::Vec3,
        hit: BodyHit,
        context: &DamageHitContext,
        effects: &mut ScriptPresentationEffects<'_>,
    ) -> GameLogicResult<()> {
        self.battle.environment.landscape.shed(
            victim_id.0,
            glam::Vec2::new(victim_position.x, victim_position.z),
        );
        use crate::game_logic::host_structure_collapse::HostStructureCollapseState;
        // An animated collapse owns its impact when the facade starts
        // moving. Instant deaths have no later contact callback.
        let victim = self.objects.get(&victim_id);
        if !victim.is_some_and(|o| {
            o.display
                .collapse
                .structure_collapse_data
                .as_ref()
                .is_some_and(|d| d.state != HostStructureCollapseState::Standing)
        }) {
            let falls = victim.is_some_and(|o| {
                o.is_kind_of(KindOf::Structure)
                    && Self::falling_height(o) >= crate::game_logic::landscape::FALLS_OVER
            });
            match self.collapse_fall_direction(victim_id).filter(|_| falls) {
                Some(dir) => self.drop_structure(victim_id, dir.into(), effects)?,
                None => {
                    self.release_surface(victim_id, None);
                }
            }
        }
        // Resolve from the original hit, after any collapse changed the source.
        if let Some(load) = context.blast.load(
            hit.damage_type,
            hit.damage,
            context.shock_wave_force(),
            || {
                hit.source
                    .and_then(|id| self.objects.get(&id))
                    .map_or(glam::Vec3::ZERO, |o| victim_position - o.get_position())
            },
        ) && let Some(body) = self.objects.get_mut(&victim_id)
        {
            load.resolve(body);
        }

        Ok(())
    }
}
