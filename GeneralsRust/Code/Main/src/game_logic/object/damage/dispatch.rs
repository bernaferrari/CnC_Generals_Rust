use super::*;

impl Object {
    pub(in crate::game_logic) fn begin_damage_with_context_and_effects_with_operation(
        &mut self,
        damage: f32,
        source: Option<ObjectId>,
        damage_type: crate::game_logic::combat::DamageType,
        death_type: crate::game_logic::host_usa_pilot::HostDeathType,
        fx_override: Option<crate::game_logic::combat::DamageType>,
        frame: u32,
        context: &DamageHitContext,
        health_events: &mut crate::game_logic::HostHealthEvents,
        ownership_events: Option<&mut crate::game_logic::host_owner_log::OwnershipEvents>,
        mut player_effects: impl FnMut(BodyPlayerEffect),
        body_fx: &mut BodyStateFxReceiver<'_>,
        operation_frame: u32,
        operation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
        yield_kill_pilot: bool,
        logic_random: Option<&game_engine::common::random_value::SessionRandom>,
    ) -> DamageApplication {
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
        let direct_healing = context.is_healing_entry()
            && matches!(damage_type, crate::game_logic::combat::DamageType::Healing);
        if !direct_healing && self.indestructible {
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

        // C++ HighlanderBody.cpp:30-37: clamp DamageInfo.in.m_amount =
        // min(amount, health - 1) for every non-DAMAGE_UNRESISTABLE type
        // BEFORE ActiveBody::attemptDamage switches on type (including Healing
        // delivered via attemptDamage, KillGarrisoned, KillPilot, Subdual, Status).
        let mut damage = damage;
        if self.highlander_body
            && !direct_healing
            && !self.battle_bus_should_intercept_lethal(damage_type, damage)
        {
            let unres = matches!(
                damage_type,
                crate::game_logic::combat::DamageType::Unresistable
            );
            let (clamped, did) = crate::game_logic::host_highlander_body::highlander_clamp_damage(
                self.health.current,
                damage,
                unres,
            );
            if did {
                damage = clamped;
            }
        }

        // C++ DAMAGE_DISARM residual: destroy mine without detonation splash.
        if matches!(damage_type, crate::game_logic::combat::DamageType::Disarm) {
            let _ = (source, death_type, damage);
            return DamageApplication::complete(self.disarm_mine_safe());
        }
        // C++ DAMAGE_DEPLOY residual: no HP on victim.
        // AssaultTransportAI::beginAssault is source-side (GameLogic combat path).
        if matches!(damage_type, crate::game_logic::combat::DamageType::Deploy) {
            let _ = (source, death_type, damage);
            return DamageApplication::complete(false);
        }
        // C++ DAMAGE_HACK residual: fire does not deal HP (effect is timer-driven).
        if matches!(damage_type, crate::game_logic::combat::DamageType::Hack) {
            let _ = (source, death_type, damage);
            return DamageApplication::complete(false);
        }
        // C++ ActiveBody.cpp:353-488 type dispatch is sim-owned. Main supplies
        // lazy object facts; the branches below execute only the returned effect.
        let type_branch_amount = crate::game_logic::armor::adjust_damage(self, damage_type, damage);
        let type_continuation = if direct_healing
            && matches!(damage_type, crate::game_logic::combat::DamageType::Healing)
        {
            None
        } else {
            match generals_sim::object::body_damage::evaluate_active_body_damage_type_branch(
                damage_type.to_store(),
                damage,
                type_branch_amount,
                context.is_kill(),
                self,
            ) {
                generals_sim::object::body_damage::ActiveBodyDamageTypeDecision::DelegateToHealing => None,
                generals_sim::object::body_damage::ActiveBodyDamageTypeDecision::ReturnNoEffect => {
                    return DamageApplication::complete(false);
                }
                generals_sim::object::body_damage::ActiveBodyDamageTypeDecision::Continue(cont) => Some(cont),
            }
        };

        // C++ DAMAGE_KILL_GARRISONED residual: structure HP untouched; occupants
        // cleared by GameLogic using pending kill count = floor(amount).
        if matches!(
            damage_type,
            crate::game_logic::combat::DamageType::KillGarrisoned
        ) {
            let amount = type_branch_amount;
            let Some(
                generals_sim::object::body_damage::ActiveBodyDamageTypeEffect::KillGarrisoned(
                    decision,
                ),
            ) = type_continuation.as_ref().map(|cont| cont.effect)
            else {
                unreachable!("sim dispatch must select kill-garrisoned for its damage type")
            };
            if decision.clearing_admitted {
                let kills = decision.kills_to_make.max(0) as u32;
                self.status.pending_kill_garrisoned =
                    self.status.pending_kill_garrisoned.saturating_add(kills);
            }
            let actual_damage = if amount > 0.0 || context.is_kill() {
                self.stamp_last_damage_cpp(source, damage_type, frame, context);
                player_effects(BodyPlayerEffect::AttackedBy {
                    victim_player: self.owner_player_id,
                    selected_source: self.last_damage_source,
                });
                if context.is_kill() {
                    self.health.current
                } else {
                    amount.max(0.0)
                }
            } else {
                0.0
            };
            let fx_type = fx_override.unwrap_or(damage_type);
            body_fx(
                self,
                BodyStateFx::ArmorDamage {
                    damage_type: fx_type,
                    actual_damage,
                    frame: frame,
                },
                context.source(),
            );
            let _ = (source, death_type);
            return DamageApplication::complete_with_actual_damage(false, actual_damage);
        }
        // DAMAGE_PENALTY: normal HP path (no special intercept).
        // C++ DAMAGE_HEALING residual: restore HP via attemptHealing; never destroys.
        // C++ ActiveBody.cpp:817-820 stamps lastDamageInfo + lastHealingTimestamp
        // (overwrites prior attacker). doDamageFX always runs (848).
        if matches!(damage_type, crate::game_logic::combat::DamageType::Healing) {
            let _ = death_type;
            // CPP ActiveBody355: Healing delivered as damage ignores m_kill.
            // Direct attemptHealing has its own admission and no such guard.
            if !direct_healing && context.is_kill() {
                return DamageApplication::complete(false);
            }
            let is_bridge = self.is_host_bridge_member();
            if self.status.effectively_dead && !is_bridge {
                return DamageApplication::complete(false);
            }
            if self.status.destroyed && !self.status.keep_as_rubble && !is_bridge {
                return DamageApplication::complete(false);
            }
            let slow_dying = self.slow_death.as_ref().is_some_and(|s| s.is_active())
                || self.jet_slow_death.as_ref().is_some_and(|j| j.is_active())
                || self
                    .helicopter_slow_death
                    .as_ref()
                    .is_some_and(|h| h.is_active());
            if !is_bridge && (self.status.keep_as_rubble || slow_dying) {
                return DamageApplication::complete(false);
            }
            let old_state = self.body_damage_state;
            let before_hp = self.health.current;
            let amount = crate::game_logic::armor::adjust_damage(self, damage_type, damage);
            if amount > 0.0 {
                let was_rubble = self.status.keep_as_rubble;
                let was_destroyed = self.status.destroyed;
                if is_bridge {
                    self.revive_from_bridge_rubble();
                }
                // CPP ActiveBody809 calls the ordinary Body operation even
                // when capped or above maximum. Never infer callbacks from
                // the input amount: only the resulting health increase counts.
                if self.health.maximum <= 0.0
                    && self.thing.template.body_kind.is_none()
                    && self.max_health > 0.0
                {
                    // Standalone bootstrap templates have no native Body row.
                    self.health.maximum = self.max_health;
                }
                self.internal_change_health_with_body_fx(amount, body_fx);
                if is_bridge && self.health.current <= 0.0 {
                    // Clearing the retained-husk adapter cannot revive a
                    // zero-maximum Body. Final health owns the dead flag.
                    self.status.keep_as_rubble = was_rubble;
                    self.status.destroyed = was_destroyed;
                }
                self.last_healing_timestamp = Some(frame);
                self.last_damage_timestamp = Some(frame);
                self.last_damage_source = source;
                self.last_damage_cleared = false;
                self.last_damage_info_type = Some(crate::game_logic::combat::DamageType::Healing);
                if self.health.current != before_hp {
                    health_events.record_applied_heal(self.id, self.health.current);
                }
                // CPP ActiveBody823: onHealing is conditional, after history
                // publication and before the released state-callback phase.
                if self.health.current > before_hp {
                    self.clear_poisoned_on_healing();
                    if is_bridge {
                        self.status.on_die_started = false;
                        // Repair starts a new death episode on this same
                        // installed bridge. The completed module receipts
                        // belong to the old episode, like the onDie latch.
                        self.native_die_runtime = Default::default();
                        self.kill_score_phase = Default::default();
                        self.kill_experience_awarded = false;
                    }
                }
            }
            return DamageApplication::Healing(HealingContinuation {
                victim_id: self.id,
                source,
                old_body_state: (amount > 0.0).then_some(old_state),
                bridge_callbacks: is_bridge.then_some(BridgeBodyCallbacks {
                    victim: self.id,
                    source,
                    input_amount: damage,
                    old_state,
                    health_changed: self.health.current > before_hp,
                    damage_type,
                    death_type,
                }),
                fx_type: fx_override.unwrap_or(damage_type),
                actual_amount: if amount > 0.0 { amount } else { 0.0 },
                frame,
            });
        }
        // DAMAGE_WATER: normal HP damage path (type distinguishes FX in C++).
        if matches!(
            damage_type,
            crate::game_logic::combat::DamageType::KillPilot
        ) {
            let amount = type_branch_amount;
            let actual_damage_dealt = if amount > 0.0 || context.is_kill() {
                if context.is_kill() {
                    self.health.current
                } else {
                    amount.max(0.0)
                }
            } else {
                0.0
            };
            let fx_type = fx_override.unwrap_or(damage_type);
            let Some(generals_sim::object::body_damage::ActiveBodyDamageTypeEffect::KillPilot(
                pilot_decision,
            )) = type_continuation.as_ref().map(|cont| cont.effect)
            else {
                unreachable!("sim dispatch must select kill-pilot for its damage type")
            };
            if pilot_decision.action
                != generals_sim::object::body_damage::KillPilotActionDecision::NoVehicle
            {
                let rider_change = matches!(
                    pilot_decision.action,
                    generals_sim::object::body_damage::KillPilotActionDecision::KillMovingRiderChangeVehicle
                        | generals_sim::object::body_damage::KillPilotActionDecision::EvacuateAndKillRider
                );
                if rider_change {
                    if matches!(
                        pilot_decision.action,
                        generals_sim::object::body_damage::KillPilotActionDecision::KillMovingRiderChangeVehicle
                    ) {
                        self.health.current = 0.0;
                        self.status.effectively_dead = true;
                        self.status.destroyed = true;
                        self.status.death_type = death_type;
                        let transition = if yield_kill_pilot {
                            self.refresh_model_condition_bits_yield_transition(
                                context.source(),
                                frame,
                                body_fx,
                            )
                        } else {
                            self.refresh_model_condition_bits_with_body_fx(
                                context.source(),
                                frame,
                                body_fx,
                            );
                            None
                        };
                        let (incoming, previous) = context.last_damage_observations();
                        let continuation = KillPilotContinuation {
                            victim_id: self.id,
                            action: KillPilotAction::MovingRiderChange,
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
                        return DamageApplication::complete_with_actual_damage(
                            true,
                            actual_damage_dealt,
                        );
                    }
                    if yield_kill_pilot {
                        let (incoming, previous) = context.last_damage_observations();
                        return DamageApplication::KillPilot(KillPilotContinuation {
                            victim_id: self.id,
                            action: KillPilotAction::StationaryRiderChange,
                            source,
                            transition: None,
                            source_fx: context.source().cloned(),
                            incoming,
                            previous,
                            damage_type,
                            fx_type,
                            amount,
                            actual_damage_dealt,
                            frame,
                            is_kill: context.is_kill(),
                            rebuild_model_bits_after_transition: false,
                        });
                    }
                    self.occupants.clear();
                    self.rider_change.ensure_scuttled();
                    if amount > 0.0 || context.is_kill() {
                        self.stamp_last_damage_cpp(source, damage_type, frame, context);
                        player_effects(BodyPlayerEffect::AttackedBy {
                            victim_player: self.owner_player_id,
                            selected_source: self.last_damage_source,
                        });
                    }
                    body_fx(
                        self,
                        BodyStateFx::ArmorDamage {
                            damage_type: fx_type,
                            actual_damage: actual_damage_dealt,
                            frame: frame,
                        },
                        context.source(),
                    );
                    if pilot_decision.record_vehicle_sniped {
                        player_effects(BodyPlayerEffect::NeutralVehicleSniped);
                    }
                    return DamageApplication::complete_with_actual_damage(
                        false,
                        actual_damage_dealt,
                    );
                }
                if yield_kill_pilot {
                    let (incoming, previous) = context.last_damage_observations();
                    return DamageApplication::KillPilot(KillPilotContinuation {
                        victim_id: self.id,
                        action: KillPilotAction::Unman,
                        source,
                        transition: None,
                        source_fx: context.source().cloned(),
                        incoming,
                        previous,
                        damage_type,
                        fx_type,
                        amount,
                        actual_damage_dealt,
                        frame,
                        is_kill: context.is_kill(),
                        rebuild_model_bits_after_transition: false,
                    });
                }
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
                if self.is_kind_of(crate::game_logic::KindOf::Vehicle) {
                    player_effects(BodyPlayerEffect::NeutralVehicleSniped);
                }
            }
            if amount > 0.0 || context.is_kill() {
                self.stamp_last_damage_cpp(source, damage_type, frame, context);
                player_effects(BodyPlayerEffect::AttackedBy {
                    victim_player: self.owner_player_id,
                    selected_source: self.last_damage_source,
                });
            }
            body_fx(
                self,
                BodyStateFx::ArmorDamage {
                    damage_type: fx_type,
                    actual_damage: actual_damage_dealt,
                    frame: frame,
                },
                context.source(),
            );
            let _ = (source, death_type);
            return DamageApplication::complete_with_actual_damage(false, actual_damage_dealt);
        }

        // C++ DAMAGE_MICROWAVE (Damage.h:63) is ordinary HP through armor.
        // IsSubdualDamage is false (Damage.h:95-107). Do not peel EMP/Microwave
        // into the subdual pool — TankArmor MICROWAVE 0% zeros HP, infantry
        // take armor-scaled HP. Host EMP is a leftover alias of Microwave.
        // C++ SUBDUAL_* is not HP and is not DAMAGE_UNRESISTABLE.
        if damage_type.is_subdual() {
            if !self.can_be_subdued() {
                return DamageApplication::complete(false);
            }
            let typed = type_branch_amount;
            self.apply_subdual_damage(
                typed,
                health_events,
                &mut crate::game_logic::ObjectAudio::callback(&mut |object, request| {
                    body_fx(object, BodyStateFx::MovementStop(request), None)
                }),
            );
            let actual_damage = if typed > 0.0 || context.is_kill() {
                self.stamp_last_damage_cpp(source, damage_type, frame, context);
                player_effects(BodyPlayerEffect::AttackedBy {
                    victim_player: self.owner_player_id,
                    selected_source: self.last_damage_source,
                });
                if context.is_kill() {
                    self.health.current
                } else {
                    typed.max(0.0)
                }
            } else {
                0.0
            };
            let fx_type = fx_override.unwrap_or(damage_type);
            body_fx(
                self,
                BodyStateFx::ArmorDamage {
                    damage_type: fx_type,
                    actual_damage,
                    frame: frame,
                },
                context.source(),
            );
            let _ = (source, death_type);
            return DamageApplication::complete_with_actual_damage(false, actual_damage);
        }
        // C++ DAMAGE_STATUS residual: amount is duration msec, not hitpoints.
        if matches!(damage_type, crate::game_logic::combat::DamageType::Status) {
            let amount = type_branch_amount;
            let Some(generals_sim::object::body_damage::ActiveBodyDamageTypeEffect::Status(
                status_decision,
            )) = type_continuation.as_ref().map(|cont| cont.effect)
            else {
                unreachable!("sim dispatch must select status for its damage type")
            };
            // C++ ActiveBody.cpp:460-464 calls doStatusDamage unconditionally
            // with REAL_TO_INT_CEIL(frames); the helper floors that integer
            // (identity) and a zero duration simply expires on the next tick.
            let frames = status_decision.frames_to_status_for.max(0) as u32;
            // Default OBJECT_STATUS_NONE: no paint. Avenger authors FAERIE_FIRE.
            if let Some(name) = context.status_name() {
                if !name.is_empty() && !name.eq_ignore_ascii_case("NONE") {
                    self.do_status_damage(name, frames, frame);
                }
            }
            let actual_damage = if amount > 0.0 || context.is_kill() {
                self.stamp_last_damage_cpp(source, damage_type, frame, context);
                player_effects(BodyPlayerEffect::AttackedBy {
                    victim_player: self.owner_player_id,
                    selected_source: self.last_damage_source,
                });
                if context.is_kill() {
                    self.health.current
                } else {
                    amount.max(0.0)
                }
            } else {
                0.0
            };
            let fx_type = fx_override.unwrap_or(damage_type);
            body_fx(
                self,
                BodyStateFx::ArmorDamage {
                    damage_type: fx_type,
                    actual_damage,
                    frame: frame,
                },
                context.source(),
            );
            let _ = (source, death_type);
            return DamageApplication::complete_with_actual_damage(false, actual_damage);
        }

        self.begin_damage_from_typed_death_with_effects_with_operation(
            damage,
            source,
            damage_type,
            death_type,
            false,
            fx_override,
            frame,
            context,
            health_events,
            &mut player_effects,
            body_fx,
            operation_frame,
            operation_effects,
            logic_random,
        )
    }

    pub(in crate::game_logic) fn begin_damage_from_typed_death_with_host_hp_at_frame(
        &mut self,
        damage: f32,
        source: Option<ObjectId>,
        damage_type: crate::game_logic::combat::DamageType,
        death_type: crate::game_logic::host_usa_pilot::HostDeathType,
        force_host_hp: bool,
        fx_override: Option<crate::game_logic::combat::DamageType>,
        frame: u32,
        context: &DamageHitContext,
        health_events: &mut crate::game_logic::HostHealthEvents,
        player_effects: &mut dyn FnMut(BodyPlayerEffect),
    ) -> DamageApplication {
        self.begin_damage_from_typed_death_with_effects(
            damage,
            source,
            damage_type,
            death_type,
            force_host_hp,
            fx_override,
            frame,
            context,
            health_events,
            player_effects,
            &mut Object::standalone_body_fx,
        )
    }

    fn begin_damage_from_typed_death_with_effects(
        &mut self,
        damage: f32,
        source: Option<ObjectId>,
        damage_type: crate::game_logic::combat::DamageType,
        death_type: crate::game_logic::host_usa_pilot::HostDeathType,
        force_host_hp: bool,
        fx_override: Option<crate::game_logic::combat::DamageType>,
        frame: u32,
        context: &DamageHitContext,
        health_events: &mut crate::game_logic::HostHealthEvents,
        player_effects: &mut dyn FnMut(BodyPlayerEffect),
        body_fx: &mut BodyStateFxReceiver<'_>,
    ) -> DamageApplication {
        self.begin_damage_from_typed_death_with_effects_with_operation(
            damage,
            source,
            damage_type,
            death_type,
            force_host_hp,
            fx_override,
            frame,
            context,
            health_events,
            player_effects,
            body_fx,
            frame,
            &mut Default::default(),
            None,
        )
    }

    fn begin_damage_from_typed_death_with_effects_with_operation(
        &mut self,
        damage: f32,
        source: Option<ObjectId>,
        damage_type: crate::game_logic::combat::DamageType,
        death_type: crate::game_logic::host_usa_pilot::HostDeathType,
        force_host_hp: bool,
        fx_override: Option<crate::game_logic::combat::DamageType>,
        frame: u32,
        context: &DamageHitContext,
        health_events: &mut crate::game_logic::HostHealthEvents,
        player_effects: &mut dyn FnMut(BodyPlayerEffect),
        body_fx: &mut BodyStateFxReceiver<'_>,
        operation_frame: u32,
        operation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
        logic_random: Option<&game_engine::common::random_value::SessionRandom>,
    ) -> DamageApplication {
        // Queued GameLogic::destroyObject is not ActiveBody effectivelyDead.
        // Object.cpp UC iteration can still call kill on this installed birth.
        if self.is_inactive_body() {
            return DamageApplication::complete(
                self.apply_inactive_body_damage(damage_type, death_type),
            );
        }
        // C++ ActiveBody::attemptDamage returns when isEffectivelyDead,
        // before armor, repulsor, and onDie.
        if self.status.effectively_dead {
            return DamageApplication::complete(false);
        }
        // OCL InvulnerableTime residual (post-eject pilot shield).
        if self.status.eject_invulnerable {
            return DamageApplication::complete(false);
        }
        let prev_health = self.health.current;
        let max_health = if self.health.maximum > 0.0 {
            self.health.maximum
        } else {
            self.max_health.max(1.0)
        };

        // C++ UndeadBody.cpp:58-68 / HighlanderBody.cpp:30-36 clamp
        // DamageInfo.in.m_amount PRE-armor, then ActiveBody applies armor
        // to the (possibly clamped) raw amount.
        let mut incoming = damage;
        let mut battle_bus_start_second = false;
        if self.battle_bus_should_intercept_lethal(damage_type, incoming) {
            incoming = incoming.min((self.health.current - 1.0).max(0.0));
            battle_bus_start_second = true;
        }
        let mut _highlander_clamped = false;
        if self.highlander_body && !battle_bus_start_second {
            // C++ HighlanderBody.cpp compares exactly against
            // DAMAGE_UNRESISTABLE.  DAMAGE_PENALTY is still ordinary damage
            // here, so it must leave the one-HP Highlander floor intact.
            let unres = matches!(
                damage_type,
                crate::game_logic::combat::DamageType::Unresistable
            );
            let (clamped, did) = crate::game_logic::host_highlander_body::highlander_clamp_damage(
                self.health.current,
                incoming,
                unres,
            );
            if did {
                incoming = clamped;
                _highlander_clamped = true;
            }
        }

        // C++ ActiveBody::attemptDamage (ActiveBody.cpp:329-330): after
        // subclass raw clamp, bail before armor / lastDamage / FX.
        if self.indestructible {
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

        // C++ ActiveBody::attemptDamage: ArmorTemplate::adjustDamage, then
        // m_damageScalar only for non-UNRESISTABLE (ActiveBody.cpp:351, 490-497).
        // No invented armor/(armor+100) extra mitigation.
        let typed = crate::game_logic::armor::adjust_damage(self, damage_type, incoming);
        let battle_plan_armor = self.battle_plan_armor_damage_scalar();
        // CPP ActiveBody497–515 owns scalar treatment, kill substitution, and
        // ordinary-hit admission. ArmorTemplate is a lazy host fact; the
        // mutable object body scalar carries the persistent battle-plan product.
        let ordinary_decision = generals_sim::object::body_damage::evaluate_ordinary_body_damage(
            generals_sim::object::body_damage::OrdinaryBodyDamageFacts {
                unresistable: matches!(
                    damage_type,
                    crate::game_logic::combat::DamageType::Unresistable
                ),
                armor_adjusted_amount: typed,
                damage_scalar: battle_plan_armor,
                // Only ordinary types reach this kernel; special-type handled/modifier
                // flags are consumed by their branches before this point.
                allow_modifier: true,
                already_handled: false,
                kill: context.is_kill(),
                current_health: self.health.current,
                indestructible: self.indestructible,
                effectively_dead: self.status.effectively_dead,
            },
        );
        let ordinary_plan = match ordinary_decision {
            generals_sim::object::body_damage::OrdinaryBodyDamageDecision::Apply(plan) => {
                Some(plan)
            }
            _ => None,
        };
        let actual_damage = ordinary_plan.map_or(0.0, |plan| plan.amount);

        // CPP ActiveBody500–520 commits canonical Body and effectively-dead
        // before lastDamageInfo/Player/onDamage. ImmortalBody's one-HP floor is
        // inside internalChangeHealth (ImmortalBody.cpp:31-37), so it clips the
        // resulting HP without rewriting actualDamageDealt.
        let old_body_state = if let Some(plan) = ordinary_plan {
            if plan.apply_health_change {
                self.internal_change_health_with_body_fx(plan.health_delta, body_fx)
            } else {
                self.body_damage_state
            }
        } else {
            self.body_damage_state
        };
        // C++ MinefieldBehavior::onDamage — next mine tick syncs virtuals from HP.
        if let Some(md) = self.mine_data.as_mut() {
            md.last_synced_health = None;
        }
        // C++ onDamage chain-detonates remaining virtuals before destroyObject.
        // A >=100 hit must not mark the pad destroyed here or the tick skips it.
        let defer_mine_death = self
            .mine_data
            .as_ref()
            .is_some_and(|md| md.defers_lethal_body_destroy());
        let destroyed = if actual_damage > 0.0
            && prev_health > 0.0
            && !self.health.is_alive()
            && !defer_mine_death
        {
            if !self.status.destroyed {
                self.status.destroyed = true;
                self.status.death_type = death_type;
                self.set_ai_state(
                    AIState::Idle,
                    frame,
                    &mut crate::game_logic::ObjectAudio::callback(&mut |object, request| {
                        body_fx(object, BodyStateFx::MovementStop(request), None)
                    }),
                );
                self.target = None;
            }
            true
        } else {
            false
        };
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
            crate::game_logic::host_damage_log::BodyHealthObservation {
                current: self.health.current,
                maximum: if self.health.maximum > 0.0 {
                    self.health.maximum
                } else {
                    self.max_health.max(0.0)
                },
            },
        );
        // C++ ActiveBody.cpp:574-581 setAttackedBy + :653 doDamageFX.
        if actual_damage > 0.0 || context.is_kill() {
            player_effects(BodyPlayerEffect::AttackedBy {
                victim_player: self.owner_player_id,
                selected_source: self.last_damage_source,
            });
        }
        // CPP ActiveBody585: damage modules observe the Player notification.
        // C++ ActiveBody.cpp:583-595 gates damage-module onDamage callbacks on
        // m_currentHealth < m_prevHealth (actual HP decrease), same as the flame
        // path below.
        // C++ ActiveBody.cpp:583-595: damage-module onDamage callbacks —
        // BaseRegenerateUpdate::onDamage and AutoHealBehavior::onDamage —
        // fire only when health actually decreased, after armor/scalar and
        // the indestructible early-return. Armor-zero or indestructible hits
        // must not restart heal delays.
        if self.health.current < prev_health {
            if let Some(br) = self.base_regenerate.as_mut() {
                br.mark_damaged();
            }
            if let Some(ah) = self.default_auto_heal.as_mut() {
                ah.mark_damaged();
            }
        }
        if actual_damage > 0.0 && self.health.current < prev_health {
            if let Some(md) = self.mine_data.as_mut() {
                md.on_damage_at(frame, actual_damage);
            }
        }
        // C++ PoisonedBehavior::onDamage residual.
        if actual_damage > 0.0 && self.health.current < prev_health {
            self.notify_poisoned_on_damage(frame, damage_type, actual_damage, death_type);
        }
        // C++ FlammableUpdate.cpp:78-100 onDamage FLAME / PARTICLE_BEAM → tryToIgnite.
        if actual_damage > 0.0
            && self.health.current < prev_health
            && matches!(
                damage_type,
                crate::game_logic::combat::DamageType::Flame
                    | crate::game_logic::combat::DamageType::ParticleBeam
            )
        {
            // C++ FlammableUpdate.cpp:88-91 gates accumulation on the
            // Object's status bits after the expiration reset + timestamp.
            let can_accumulate =
                !self.has_object_status_bit("AFLAME") && !self.has_object_status_bit("BURNED");
            if let Some(fs) = self.fire_spread.as_mut() {
                if fs.apply_flame_damage_before_ignite(actual_damage, frame, can_accumulate) {
                    self.apply_flammable_ignite_visuals_with_body_fx(
                        context.source(),
                        frame,
                        body_fx,
                    );
                }
            }
        }
        DamageApplication::Active(ActiveDamageContinuation {
            victim_id: self.id,
            source,
            fx_type: fx_override.unwrap_or(damage_type),
            actual_damage,
            old_body_state: Some(old_body_state),
            bridge_callbacks: self.is_host_bridge_member().then_some(BridgeBodyCallbacks {
                victim: self.id,
                source,
                input_amount: incoming,
                old_state: old_body_state,
                health_changed: self.health.current < prev_health,
                damage_type,
                death_type,
            }),
            frame,
            lethal: destroyed,
            start_second_life: battle_bus_start_second,
        })
    }
}
