use super::*;
use crate::game_logic::{HostHealthEvents, combat::DamageType, host_usa_pilot::HostDeathType};
use generals_sim::object::body_damage::{
    self, ActiveBodyDamageTypeDecision as Decision, ActiveBodyDamageTypeEffect as Effect,
    KillPilotActionDecision as PilotAction,
};

/// Input shared by the dispatch, healing and direct HP paths. Keep the
/// pre-armor amount for garrison kills, bridge callbacks and bus interception.
#[derive(Clone, Copy)]
pub(in crate::game_logic) struct BodyHit {
    pub(in crate::game_logic) damage: f32,
    pub(in crate::game_logic) source: Option<ObjectId>,
    pub(in crate::game_logic) damage_type: DamageType,
    pub(in crate::game_logic) death_type: HostDeathType,
    fx_type: DamageType,
    pub(in crate::game_logic) frame: u32,
}

impl BodyHit {
    pub(in crate::game_logic) fn new(
        damage: f32,
        source: Option<ObjectId>,
        damage_type: DamageType,
        death_type: HostDeathType,
        fx_override: Option<DamageType>,
        frame: u32,
    ) -> Self {
        Self {
            damage,
            source,
            damage_type,
            death_type,
            fx_type: fx_override.unwrap_or(damage_type),
            frame,
        }
    }
}

/// Effects are delivered synchronously, including before a rider transition yields.
pub(super) struct BodyFeedback<'a, 'fx> {
    pub(super) health_events: &'a mut HostHealthEvents,
    pub(super) player_effects: &'a mut dyn FnMut(BodyPlayerEffect),
    pub(super) body_fx: &'a mut BodyStateFxReceiver<'fx>,
}

impl Object {
    pub(in crate::game_logic) fn dispatch_body_hit(
        &mut self,
        hit: BodyHit,
        context: &DamageHitContext,
        health_events: &mut HostHealthEvents,
        ownership_events: Option<&mut crate::game_logic::host_owner_log::OwnershipEvents>,
        mut player_effects: impl FnMut(BodyPlayerEffect),
        body_fx: &mut BodyStateFxReceiver<'_>,
        operation_frame: u32,
        operation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
        yield_kill_pilot: bool,
        logic_random: Option<&game_engine::common::random_value::SessionRandom>,
    ) -> DamageApplication {
        let BodyHit {
            damage,
            source,
            damage_type,
            death_type,
            fx_type,
            frame,
        } = hit;
        // C++ InactiveBody::attemptDamage (InactiveBody.cpp:53-86): no HP except
        // DAMAGE_UNRESISTABLE (onDie once, never DamageFX).
        if self.is_inactive_body() {
            return DamageApplication::complete(
                self.apply_inactive_body_damage(damage_type, death_type),
            );
        }
        // C++ HiveStructureBody::attemptDamage (HiveStructureBody.cpp:45-112)
        // forwards to resident slave/rider Objects. Only the receiving world
        // owns those children (GameLogic::try_owned_hive_structure_damage);
        // a bare Object has no synthetic slave roster to damage.
        // C++ ActiveBody::attemptDamage (ActiveBody.cpp:329-330) bails before
        // type switch / armor / HP when m_indestructible.
        let direct_healing =
            context.is_healing_entry() && matches!(damage_type, DamageType::Healing);
        if !direct_healing && self.active_body_ledger.indestructible {
            // UndeadBody.cpp:58-72 selects second life before calling
            // ActiveBody. Its subclass continuation still runs when the
            // indestructible ActiveBody returns without accepting damage.
            if self.battle_bus_should_intercept_lethal(damage_type, damage) {
                self.start_battle_bus_second_life_with_body_fx_with_operation(
                    frame,
                    context.source(),
                    body_fx,
                    operation_frame,
                    operation_effects,
                    logic_random,
                );
            }
            return DamageApplication::complete(false);
        }
        // CPP ActiveBody337 rejects every damage request on a dead body.
        // Only Object::attemptHealing reaches the bridge exception at795.
        if !direct_healing && self.status.effectively_dead {
            return DamageApplication::complete(false);
        }

        // Deploy and Hack act on the source or on timers, never on victim HP.
        match damage_type {
            DamageType::Disarm => return DamageApplication::complete(self.disarm_mine_safe()),
            DamageType::Deploy | DamageType::Hack => return DamageApplication::complete(false),
            _ => {}
        }

        let damage = if !direct_healing
            && self.condition.damage.highlander_body
            && !self.battle_bus_should_intercept_lethal(damage_type, damage)
        {
            self.highlander_damage(damage_type, damage)
        } else {
            damage
        };
        let hit = BodyHit { damage, ..hit };
        let amount = crate::game_logic::armor::adjust_damage(self, damage_type, damage);
        // Direct attemptHealing bypasses the kill guard on damage-delivered healing.
        let decision = if direct_healing {
            Decision::DelegateToHealing
        } else {
            body_damage::evaluate_active_body_damage_type_branch(
                damage_type.to_store(),
                damage,
                amount,
                context.is_kill(),
                self,
            )
        };
        let effect = match decision {
            Decision::ReturnNoEffect => return DamageApplication::complete(false),
            Decision::DelegateToHealing => {
                return self.begin_body_healing(hit, amount, health_events, body_fx);
            }
            Decision::Continue(plan) => plan.effect,
        };

        // The moving rider can die before the continuation is built. Capture
        // the reported amount while its pre-hit health is still available.
        let actual_damage = if context.is_kill() {
            self.active_body_ledger.health.current
        } else {
            amount.max(0.0)
        };
        let mut sniped_after_fx = false;
        match effect {
            Effect::Ordinary => {
                return self.begin_hp_damage(
                    hit,
                    Some(amount),
                    context,
                    BodyFeedback {
                        health_events,
                        player_effects: &mut player_effects,
                        body_fx,
                    },
                    operation_frame,
                    operation_effects,
                    logic_random,
                );
            }
            Effect::KillGarrisoned(plan) => {
                if plan.clearing_admitted {
                    let pending = &mut self.status.passengers.kill_garrisoned;
                    *pending = pending.saturating_add(plan.kills_to_make.max(0) as u32);
                }
            }
            Effect::Status(plan) => {
                // ActiveBody.cpp:460-464 also applies zero-duration statuses.
                if let Some(name) = context.status_name()
                    && !name.is_empty()
                    && !name.eq_ignore_ascii_case("NONE")
                {
                    self.do_status_damage(name, plan.frames_to_status_for.max(0) as u32, frame);
                }
            }
            Effect::Subdual(plan) => self.apply_subdual_plan(
                plan,
                health_events,
                &mut crate::game_logic::ObjectAudio::callback(&mut |object, request| {
                    body_fx(object, BodyStateFx::MovementStop(request), None)
                }),
            ),
            Effect::KillPilot(plan) => match plan.action {
                PilotAction::NoVehicle => {}
                PilotAction::EvacuateAndKillRider if !yield_kill_pilot => {
                    self.transit.occupants.clear();
                    self.rider_change.ensure_scuttled();
                    sniped_after_fx = plan.record_vehicle_sniped;
                }
                PilotAction::UnmanVehicle if !yield_kill_pilot => {
                    self.unman_damaged_vehicle(
                        frame,
                        context,
                        health_events,
                        ownership_events,
                        operation_effects,
                        body_fx,
                    );
                    if self.is_kind_of(crate::game_logic::KindOf::Vehicle) {
                        player_effects(BodyPlayerEffect::NeutralVehicleSniped);
                    }
                }
                action => {
                    return self.begin_pilot_transition(
                        hit,
                        action,
                        amount,
                        actual_damage,
                        context,
                        yield_kill_pilot,
                        BodyFeedback {
                            health_events,
                            player_effects: &mut player_effects,
                            body_fx,
                        },
                    );
                }
            },
        }

        // Already-handled damage skips HP but still records attacks before FX.
        if amount > 0.0 || context.is_kill() {
            self.stamp_last_damage_cpp(source, damage_type, frame, context);
            player_effects(self.attacked_by_effect());
        }
        body_fx(
            self,
            BodyStateFx::ArmorDamage {
                damage_type: fx_type,
                actual_damage,
                frame,
            },
            context.source(),
        );
        if sniped_after_fx {
            player_effects(BodyPlayerEffect::NeutralVehicleSniped);
        }
        DamageApplication::complete_with_actual_damage(false, actual_damage)
    }

    fn unman_damaged_vehicle(
        &mut self,
        frame: u32,
        context: &DamageHitContext,
        health_events: &mut HostHealthEvents,
        ownership_events: Option<&mut crate::game_logic::host_owner_log::OwnershipEvents>,
        operation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
        body_fx: &mut BodyStateFxReceiver<'_>,
    ) {
        self.apply_kill_pilot_unmanned_at_frame(
            health_events,
            &mut crate::game_logic::ObjectAudio::callback(&mut |object, request| {
                body_fx(object, BodyStateFx::MovementStop(request), None)
            }),
            frame,
        );
        if let Some(output) = ownership_events {
            self.set_team_and_owner_with_partition_context(
                crate::game_logic::Team::Neutral,
                context.neutral_player_id(),
                output,
                operation_effects.partition.as_deref_mut(),
            );
        } else {
            // Detached bodies have no session owner/output; preserve
            // that explicit absence instead of discovering a Player.
            let _ = self.set_team_state_with_partition_context(
                crate::game_logic::Team::Neutral,
                operation_effects.partition.as_deref_mut(),
            );
        }
    }

    fn begin_pilot_transition(
        &mut self,
        hit: BodyHit,
        action: PilotAction,
        amount: f32,
        actual_damage_dealt: f32,
        context: &DamageHitContext,
        yield_kill_pilot: bool,
        feedback: BodyFeedback<'_, '_>,
    ) -> DamageApplication {
        let BodyFeedback {
            health_events,
            player_effects,
            body_fx,
        } = feedback;
        let BodyHit {
            frame,
            source,
            death_type,
            damage_type,
            fx_type,
            ..
        } = hit;
        let action = match action {
            PilotAction::KillMovingRiderChangeVehicle => KillPilotAction::MovingRiderChange,
            PilotAction::EvacuateAndKillRider => KillPilotAction::StationaryRiderChange,
            PilotAction::UnmanVehicle => KillPilotAction::Unman,
            PilotAction::NoVehicle => unreachable!("no pilot transition on a non-vehicle"),
        };
        let mut transition = None;
        if action == KillPilotAction::MovingRiderChange {
            self.active_body_ledger.health.current = 0.0;
            self.status.effectively_dead = true;
            self.status.destroyed = true;
            self.status.death.kind = death_type;
            if yield_kill_pilot {
                transition = self.refresh_model_condition_bits_yield_transition(
                    context.source(),
                    frame,
                    body_fx,
                );
            } else {
                self.refresh_model_condition_bits_with_body_fx(context.source(), frame, body_fx);
            }
        }
        let (incoming, previous) = context.last_damage_observations();
        let continuation = KillPilotContinuation {
            victim_id: self.id,
            action,
            source,
            rebuild_model_bits_after_transition: transition.is_some(),
            transition,
            source_fx: context.source().cloned(),
            incoming,
            previous,
            damage_type,
            fx_type,
            amount,
            actual_damage_dealt,
            frame,
            is_kill: context.is_kill(),
        };
        if yield_kill_pilot {
            return DamageApplication::KillPilot(continuation);
        }
        self.finish_kill_pilot_after_transition(
            &continuation,
            health_events,
            player_effects,
            body_fx,
        );
        DamageApplication::complete_with_actual_damage(true, actual_damage_dealt)
    }

    fn highlander_damage(&self, damage_type: DamageType, damage: f32) -> f32 {
        // HighlanderBody.cpp:30-37 clamps raw input even for damage-delivered healing.
        crate::game_logic::host_highlander_body::highlander_clamp_damage(
            self.active_body_ledger.health.current,
            damage,
            matches!(damage_type, DamageType::Unresistable),
        )
        .0
    }

    fn begin_body_healing(
        &mut self,
        hit: BodyHit,
        amount: f32,
        health_events: &mut HostHealthEvents,
        body_fx: &mut BodyStateFxReceiver<'_>,
    ) -> DamageApplication {
        let BodyHit {
            damage,
            source,
            damage_type,
            death_type,
            fx_type,
            frame,
        } = hit;
        let is_bridge = self.is_host_bridge_member();
        let slow_dying = self.life.slow_death.as_ref().is_some_and(|s| s.is_active())
            || self
                .life
                .demise
                .jet_slow_death
                .as_ref()
                .is_some_and(|j| j.is_active())
            || self
                .life
                .demise
                .helicopter_slow_death
                .as_ref()
                .is_some_and(|h| h.is_active());
        if !is_bridge
            && (self.status.effectively_dead
                || self.status.destroyed
                || self.status.death.keep_as_rubble
                || slow_dying)
        {
            return DamageApplication::complete(false);
        }
        let old_state = self.active_body_ledger.body_damage_state;
        let before_hp = self.active_body_ledger.health.current;

        if amount > 0.0 {
            let was_rubble = self.status.death.keep_as_rubble;
            let was_destroyed = self.status.destroyed;
            if is_bridge {
                self.revive_from_bridge_rubble();
            }
            // CPP ActiveBody809 calls the ordinary Body operation even
            // when capped or above maximum. Never infer callbacks from
            // the input amount: only the resulting health increase counts.
            if self.active_body_ledger.health.maximum <= 0.0
                && self.thing.template.body.body_kind.is_none()
                && self.active_body_ledger.max_health > 0.0
            {
                // Standalone bootstrap templates have no native Body row.
                self.active_body_ledger.health.maximum = self.active_body_ledger.max_health;
            }
            self.internal_change_health_with_body_fx(amount, body_fx);
            if is_bridge && self.active_body_ledger.health.current <= 0.0 {
                // Clearing the retained-husk adapter cannot revive a
                // zero-maximum Body. Final health owns the dead flag.
                self.status.death.keep_as_rubble = was_rubble;
                self.status.destroyed = was_destroyed;
            }
            self.active_body_ledger.last_healing_timestamp = Some(frame);
            self.active_body_ledger.last_damage_timestamp = Some(frame);
            self.condition.damage.last_damage_source = source;
            self.active_body_ledger.last_damage_cleared = false;
            self.active_body_ledger.last_damage_info_type = Some(DamageType::Healing);
            if self.active_body_ledger.health.current != before_hp {
                health_events.record_applied_heal(self.id, self.active_body_ledger.health.current);
            }
            // CPP ActiveBody823: onHealing is conditional, after history
            // publication and before the released state-callback phase.
            if self.active_body_ledger.health.current > before_hp {
                self.clear_poisoned_on_healing();
                if is_bridge {
                    self.status.death.started = false;
                    // Repair starts a new death episode on this same
                    // installed bridge. The completed module receipts
                    // belong to the old episode, like the onDie latch.
                    self.life.native_die_runtime = Default::default();
                    self.life.demise.kill_score_phase = Default::default();
                    self.active_body_ledger.kill_experience_awarded = false;
                }
            }
        }
        DamageApplication::Healing(HealingContinuation {
            victim_id: self.id,
            source,
            old_body_state: (amount > 0.0).then_some(old_state),
            bridge_callbacks: is_bridge.then_some(BridgeBodyCallbacks {
                victim: self.id,
                source,
                input_amount: damage,
                old_state,
                health_changed: self.active_body_ledger.health.current > before_hp,
                damage_type,
                death_type,
            }),
            fx_type,
            actual_amount: amount.max(0.0),
            frame,
        })
    }

    pub(super) fn begin_hp_damage(
        &mut self,
        hit: BodyHit,
        adjusted: Option<f32>,
        context: &DamageHitContext,
        feedback: BodyFeedback<'_, '_>,
        operation_frame: u32,
        operation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
        logic_random: Option<&game_engine::common::random_value::SessionRandom>,
    ) -> DamageApplication {
        let BodyFeedback {
            health_events,
            player_effects,
            body_fx,
        } = feedback;
        let BodyHit {
            damage,
            source,
            damage_type,
            death_type,
            fx_type,
            frame,
        } = hit;
        // Direct field damage skips the dispatcher. Check inactive bodies
        // here only when they have not already passed its admission gates.
        if adjusted.is_none() && self.is_inactive_body() {
            return DamageApplication::complete(
                self.apply_inactive_body_damage(damage_type, death_type),
            );
        }
        // The post-ejection shield blocks HP damage on both paths.
        if self.status.effectively_dead || self.status.ejection.invulnerable {
            return DamageApplication::complete(false);
        }
        let prev_health = self.active_body_ledger.health.current;

        // Direct field hits enter here without passing the type switch. A bus
        // intercept changes the raw input, so armor must use the new amount.
        let battle_bus_start_second = self.battle_bus_should_intercept_lethal(damage_type, damage);
        let incoming = if battle_bus_start_second {
            damage.min((prev_health - 1.0).max(0.0))
        } else if adjusted.is_none() && self.condition.damage.highlander_body {
            self.highlander_damage(damage_type, damage)
        } else {
            damage
        };
        if self.active_body_ledger.indestructible {
            if battle_bus_start_second {
                self.start_battle_bus_second_life_with_body_fx_with_operation(
                    frame,
                    context.source(),
                    body_fx,
                    operation_frame,
                    operation_effects,
                    logic_random,
                );
            }
            return DamageApplication::complete(false);
        }
        let typed = adjusted
            .filter(|_| !battle_bus_start_second)
            .unwrap_or_else(|| {
                crate::game_logic::armor::adjust_damage(self, damage_type, incoming)
            });
        let (actual_damage, old_body_state) =
            self.apply_ordinary_hit(damage_type, typed, context.is_kill(), body_fx);
        // MinefieldBehavior syncs from HP next tick. Delay destruction until
        // the remaining virtual mines have chain-detonated.
        let defer_mine_death = self.effects.mine_data.as_mut().is_some_and(|mine| {
            mine.last_synced_health = None;
            mine.defers_lethal_body_destroy()
        });
        let destroyed = actual_damage > 0.0
            && prev_health > 0.0
            && !self.active_body_ledger.health.is_alive()
            && !defer_mine_death;
        if destroyed && !self.status.destroyed {
            self.status.destroyed = true;
            self.status.death.kind = death_type;
            self.stop_targeting_on_death(frame, body_fx);
        }
        // C++ ActiveBody.cpp:501-572: lastDamageInfo only when amount>0 or kill,
        // after armor+scalar. Same-or-next-frame prefers VEHICLE/INFANTRY/faction
        // structure over projectiles; 0-amount crush FX does not stamp.
        if actual_damage > 0.0 || context.is_kill() {
            self.stamp_last_damage_cpp(source, damage_type, frame, context);
        }
        health_events.record_applied_damage(
            self.id,
            actual_damage,
            source,
            destroyed,
            damage_type.to_store() as u32,
            self.body_health_observation(),
        );
        // C++ ActiveBody.cpp:574-581 setAttackedBy + :653 doDamageFX.
        if actual_damage > 0.0 || context.is_kill() {
            player_effects(self.attacked_by_effect());
        }

        // ActiveBody.cpp:583-595 only notifies damage modules on an HP decrease.
        if self.active_body_ledger.health.current < prev_health {
            self.notify_body_damage(hit, actual_damage, context, body_fx);
        }
        DamageApplication::Active(ActiveDamageContinuation {
            victim_id: self.id,
            source,
            fx_type,
            actual_damage,
            old_body_state: Some(old_body_state),
            bridge_callbacks: self.is_host_bridge_member().then_some(BridgeBodyCallbacks {
                victim: self.id,
                source,
                input_amount: incoming,
                old_state: old_body_state,
                health_changed: self.active_body_ledger.health.current < prev_health,
                damage_type,
                death_type,
            }),
            frame,
            lethal: destroyed,
            start_second_life: battle_bus_start_second,
        })
    }

    fn apply_ordinary_hit(
        &mut self,
        damage_type: DamageType,
        typed: f32,
        kill: bool,
        body_fx: &mut BodyStateFxReceiver<'_>,
    ) -> (f32, generals_sim::object::BodyDamageType) {
        let battle_plan_armor = self.battle_plan_armor_damage_scalar();
        // CPP ActiveBody497–515 owns scalar treatment, kill substitution, and
        // ordinary-hit admission. ArmorTemplate is a lazy host fact; the
        // mutable object body scalar carries the persistent battle-plan product.
        let ordinary_decision =
            body_damage::evaluate_ordinary_body_damage(body_damage::OrdinaryBodyDamageFacts {
                unresistable: matches!(damage_type, DamageType::Unresistable),
                armor_adjusted_amount: typed,
                damage_scalar: battle_plan_armor,
                // Only ordinary types reach this kernel; special-type handled/modifier
                // flags are consumed by their branches before this point.
                allow_modifier: true,
                already_handled: false,
                kill,
                current_health: self.active_body_ledger.health.current,
                indestructible: self.active_body_ledger.indestructible,
                effectively_dead: self.status.effectively_dead,
            });
        let body_damage::OrdinaryBodyDamageDecision::Apply(plan) = ordinary_decision else {
            return (0.0, self.active_body_ledger.body_damage_state);
        };
        // ImmortalBody's one-HP floor clips HP, never reported damage.
        let old_state = if plan.apply_health_change {
            self.internal_change_health_with_body_fx(plan.health_delta, body_fx)
        } else {
            self.active_body_ledger.body_damage_state
        };
        (plan.amount, old_state)
    }

    fn notify_body_damage(
        &mut self,
        hit: BodyHit,
        actual_damage: f32,
        context: &DamageHitContext,
        body_fx: &mut BodyStateFxReceiver<'_>,
    ) {
        if let Some(br) = self.condition.healing.base_regenerate.as_mut() {
            br.mark_damaged();
        }
        if let Some(ah) = self.condition.healing.default_auto_heal.as_mut() {
            ah.mark_damaged();
        }

        if actual_damage <= 0.0 {
            return;
        }
        let BodyHit {
            frame,
            damage_type,
            death_type,
            ..
        } = hit;
        if let Some(md) = self.effects.mine_data.as_mut() {
            md.on_damage_at(frame, actual_damage);
        }
        self.notify_poisoned_on_damage(frame, damage_type, actual_damage, death_type);
        if !matches!(damage_type, DamageType::Flame | DamageType::ParticleBeam) {
            return;
        }
        let can_accumulate =
            !self.has_object_status_bit("AFLAME") && !self.has_object_status_bit("BURNED");
        if let Some(fs) = self.condition.damage.fire_spread.as_mut()
            && fs.apply_flame_damage_before_ignite(actual_damage, frame, can_accumulate)
        {
            self.apply_flammable_ignite_visuals_with_body_fx(context.source(), frame, body_fx);
        }
    }
}
