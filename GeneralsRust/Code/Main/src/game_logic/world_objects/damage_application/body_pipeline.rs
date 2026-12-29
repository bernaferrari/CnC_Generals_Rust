//! Core synchronous `ActiveBody::attemptDamage` pipeline orchestrator:
//! hive forwarding, body begin, slaver/kill-pilot/reaction/bridge/state
//! callbacks, kill XP, `onDie`, `DamageFX`, and finish.
use super::*;

impl GameLogic {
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
            receiving_effects.script_events = Some(interpreter);
        }
        let effects = &mut receiving_effects;

        // Before any reentrant world callback, ActiveBody can select either
        // this impact's source or its retained same/previous-frame source.
        // Resolve both from this receiving object store; the bounded body phase
        // cannot remove or transfer either source before its Player callback.
        let Some(previous_source) = self
            .objects
            .get(&victim_id)
            .map(|victim| victim.condition.damage.last_damage_source)
        else {
            return Ok(None);
        };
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
                self.roster.players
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
        let frame = self.timing.frame;
        let Some(victim) = self.objects.get(&victim_id) else {
            return Ok(None);
        };
        let before_hp = victim.active_body_ledger.health.current;
        let can_subdue_active_producer = damage_type.is_subdual()
            && victim.producer_energy_on_disabled_edge().is_some()
            && !victim.has_disabled_type();
        let callback_player = self.local_player_id();
        #[cfg(feature = "game_client")]
        let begin_armor_source = source_id
            .and_then(|id| self.objects.get(&id))
            .map(crate::game_logic::host_transition_damage_fx::snapshot_damage_fx_source);
        #[cfg(feature = "game_client")]
        let begin_secondaries = [source_id, previous_source].map(|id| {
            id.and_then(|id| self.objects.get(&id)).map(|object| {
                Self::observe_host_fx_object(object, callback_player, self.services.world_services.shroud())
            })
        });
        let Some(mut application) = self.begin_body_damage_phase(
            victim_id,
            damage,
            source_id,
            &source_players,
            damage_type,
            death_type,
            fx_override,
            frame,
            callback_player,
            &context,
            #[cfg(feature = "game_client")]
            begin_armor_source.as_ref(),
            #[cfg(feature = "game_client")]
            &begin_secondaries,
            effects,
        ) else {
            return Ok(None);
        };
        // ActiveBody.cpp:583-593 invokes DamageModuleInterface::onDamage only
        // when current health actually decreased. SpawnBehavior uses that
        // callback to forward the post-armor DamageInfo amount to each exact
        // live roster child; keep it behind the released victim borrow so the
        // child mutations cannot alias the parent Body callback.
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
            frame,
            callback_player,
            &source_players,
            #[cfg(feature = "game_client")]
            &begin_secondaries,
            effects,
        )? {
            return Ok(None);
        }
        let victim = self
            .objects
            .get(&victim_id)
            .expect("Body phase preserves receiving victim");
        let hp_lost = (before_hp - victim.active_body_ledger.health.current).max(0.0);
        let hp_gained = (victim.active_body_ledger.health.current - before_hp).max(0.0);
        let victim_identity = self.live_draw_playback_identity(victim);
        let victim_position = victim.get_position();
        let subdued_producer = can_subdue_active_producer && victim.status.disabled.subdued;
        // Record the actual loss before reactive weapons or onDie can
        // re-enter this body and before an instant collapse releases debris.
        if hp_lost > 0.
            && self.rules.motion_rules.enhanced()
            && !context.is_kill()
            && victim.is_kind_of(crate::game_logic::KindOf::Structure)
            && let Some(from) = context.blast.origin(victim_position, || {
                source_id
                    .and_then(|id| self.objects.get(&id))
                    .map(|o| o.get_position())
            })
        {
            self.note_section_damage(victim_id, from, hp_lost, crate::game_logic::hit_cause::Cause::of(damage_type));
        }
        self.admit_object_drawable_deselection(victim_id);
        self.admit_host_radar_disabled_edges(victim_id);
        if subdued_producer {
            self.admit_owned_producer_energy_edge(victim_id, true);
        }
        // CPP ActiveBody585–600 calls onDamage before scoreTheKill/onDie.
        // Release the body loan before forceFireWeapon can damage other owners
        // or reenter this same object; every next hit resolves it afresh.
        let mut reaction_callback_ran = false;
        let has_installed_reaction_weapons = self
            .objects
            .get(&victim_id)
            .is_some_and(|object| !object.abilities.powers.temporary_weapon_runtime.damaged.is_empty());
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
        } else if hp_lost > 0.0
            && !healing
            && has_installed_reaction_weapons
            && let Some(actual_damage) = application.actual_damage_dealt()
        {
            // Offer source-ordered modules before bridge/state/Die callbacks.
            reaction_callback_ran = true;
            self.execute_temporary_weapon_on_damage_with_effects(
                victim_id,
                actual_damage,
                damage_type.to_store() as u32,
                effects,
            )?;
        }
        if reaction_callback_ran && !self.victim_matches_identity(victim_id, &victim_identity) {
            // A reentrant callback retired/reset this incarnation. Its
            // continuation must never be completed against a replacement ID.
            return Ok(None);
        }
        let bridge_callbacks = application.bridge_callbacks();
        if let Some(callbacks) = bridge_callbacks {
            self.complete_owned_bridge_body_callbacks_with_effects(callbacks, effects)?;
            if !self.victim_matches_identity(victim_id, &victim_identity) {
                return Ok(None);
            }
        }
        let callback_source = application
            .source_id()
            .and_then(|id| self.objects.get(&id))
            .map(crate::game_logic::host_transition_damage_fx::snapshot_damage_fx_source);
        let Some(transition_callback_ran) = self.complete_body_state_callbacks_phase(
            victim_id,
            &victim_identity,
            &mut application,
            callback_source.as_ref(),
            effects,
        )?
        else {
            return Ok(None);
        };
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
                        o.active_body_ledger.health.current <= 0.0
                            && !o
                                .effects.mine_data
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
                && let Some(source) = source_id
            {
                self.award_score_the_kill_experience_with_effects_and_interpreter(
                    source,
                    victim_id,
                    context.topple_interpreter(),
                    effects,
                )
                .expect("damage kill XP callback must complete");
            }
            // The XP promotion callback can reenter world code and replace the
            // victim under the same numeric ID. Do not run onDie against that
            // new birth; this method already owns the original identity.
            if !self.victim_matches_identity(victim_id, &victim_identity) {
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
        let destroyed = self.dispatch_damage_fx_and_finish_phase(
            victim_id,
            application,
            source.as_ref(),
            after_damage_fx,
            effects,
        );
        if destroyed && hp_lost > 0. && self.rules.motion_rules.enhanced() && !context.is_kill() {
            self.battle.environment.landscape.shed(
                victim_id.0,
                glam::Vec2::new(victim_position.x, victim_position.z),
            );
        }
        if destroyed
            && hp_lost > 0.
            && self.rules.motion_rules.enhanced()
            && !context.is_kill()
        {
            use crate::game_logic::host_structure_collapse::HostStructureCollapseState;
            // An animated collapse owns its impact when the facade starts
            // moving. Instant deaths have no later contact callback.
            if !self.objects.get(&victim_id).is_some_and(|o| {
                o.display.collapse.structure_collapse_data
                    .as_ref()
                    .is_some_and(|d| d.state != HostStructureCollapseState::Standing)
            }) {
                let falls = self.objects.get(&victim_id)
                    .is_some_and(|o| o.is_kind_of(KindOf::Structure) && Self::falling_height(o) >= crate::game_logic::landscape::FALLS_OVER);
                match self.collapse_fall_direction(victim_id).filter(|_| falls) {
                    Some(dir) => self.drop_structure(victim_id, dir.into(), effects)?,
                    None => { self.release_surface(victim_id, None); }
                }
            }
        }
        // Only the lethal transition owns a fling. Living shock recipients
        // still use the ordinary force accumulator. Scripted kills have no
        // physical impact and simultaneous fields resolve their own sum.
        if destroyed && hp_lost > 0. && self.rules.motion_rules.enhanced() && !context.is_kill()
            && let Some(load) = context.blast.load(damage_type, damage, context.shock_wave_force(), || {
                source_id.and_then(|id| self.objects.get(&id))
                    .map_or(glam::Vec3::ZERO, |o| victim_position - o.get_position())
            })
            && let Some(body) = self.objects.get_mut(&victim_id)
        {
            load.resolve(body);
        }
        Ok(Some(OwnedDamageResult {
            destroyed,
            hp_lost,
            actual_damage_dealt,
        }))
    }
}
