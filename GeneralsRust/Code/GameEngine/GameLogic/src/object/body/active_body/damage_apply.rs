use super::*;

/// Lazy object/body facts supplied to the sim-owned ActiveBody damage-type
/// branch. A borrowed recipient is preferred because it is the exact object
/// whose body is running; the registry handle is only the legacy fallback.
struct ActiveBodyDamageTypeFacts<'a> {
    body: &'a ActiveBody,
    recipient: Option<&'a Object>,
    owner: Option<Arc<RwLock<Object>>>,
}

impl<'a> ActiveBodyDamageTypeFacts<'a> {
    fn object_fact<R>(&self, fact: impl FnOnce(&Object) -> R) -> Option<R> {
        if let Some(recipient) = self.recipient {
            return Some(fact(recipient));
        }
        self.owner.as_ref()?.read().ok().map(|guard| fact(&guard))
    }

    fn contain_fact<R>(
        &self,
        fact: impl FnOnce(&dyn crate::modules::ContainModuleInterface) -> R,
    ) -> Option<R> {
        self.object_fact(|obj| {
            obj.get_contain()
                .and_then(|contain| contain.lock().ok().map(|guard| fact(&*guard)))
        })?
    }
}

impl<'a> generals_sim::object::body_damage::ActiveBodySpecialDamageHostFacts
    for ActiveBodyDamageTypeFacts<'a>
{
    fn kill_pilot_victim_is_vehicle(&mut self) -> bool {
        self.object_fact(|obj| obj.is_kind_of(crate::common::KindOf::Vehicle))
            .unwrap_or(false)
    }

    fn kill_pilot_rider_change_contain(&mut self) -> bool {
        self.contain_fact(|contain| contain.is_rider_change_contain())
            .unwrap_or(false)
    }

    fn kill_pilot_rider_change_moving(&mut self) -> bool {
        self.object_fact(|obj| obj.is_moving()).unwrap_or(false)
    }

    fn kill_garrisoned_contain_count(&mut self) -> usize {
        self.contain_fact(|contain| contain.get_contained_count())
            .unwrap_or(0)
    }

    fn kill_garrisoned_is_garrisonable(&mut self) -> bool {
        self.contain_fact(|contain| contain.is_garrisonable())
            .unwrap_or(false)
    }

    fn kill_garrisoned_immune_to_clear_building_attacks(&mut self) -> bool {
        self.contain_fact(|contain| contain.is_immune_to_clear_building_attacks())
            .unwrap_or(true)
    }

    fn subdual_body_facts(&mut self) -> generals_sim::object::body_damage::SubdualBodyFacts {
        generals_sim::object::body_damage::SubdualBodyFacts {
            subdual_damage_cap: self.body.with_module_data(|data| data.subdual_damage_cap),
            current_subdual_damage: self.body.state.current_subdual_damage,
            maximum_health: self.body.state.max_health,
        }
    }
}

impl ActiveBody {
    pub(super) fn attempt_damage_with_owner_context(
        &mut self,
        damage_info: &mut DamageInfo,
        context: Option<&super::super::body_module::BodyDamageContext>,
    ) -> BodyResult<()> {
        // C++ ActiveBody::attemptDamage always applies local HP damage and records
        // lastDamageInfo (including death type). Owner/registry lookups already
        // no-op when the dual-world registry is empty; do not skip the hull path.
        // OCL diesOnBadLand / WaveGuide use DAMAGE_WATER + DEATH_FLOODED via this
        // path instead of Object::kill().
        damage_info.sync_from_input();

        self.validate_armor_and_damage_fx()?;

        // C++ ActiveBody.cpp:329 returns before clearing output.
        {
            let state = &self.state;
            if state.indestructible {
                return Ok(());
            }
        }

        // Initialize output values
        damage_info.output.actual_damage_dealt = 0.0;
        damage_info.output.actual_damage_clipped = 0.0;

        let recipient = context.map(|context| context.recipient);
        let attacker = context.and_then(|context| context.attacker);
        let world = recipient.and_then(Object::owning_world_services);
        let registry = world.as_ref().map(|world| world.object_registry());
        let borrowed_source = |id| {
            recipient
                .filter(|source| source.get_id() == id)
                .or_else(|| attacker.filter(|source| source.get_id() == id))
        };

        // ActiveBody.cpp:335–345 reads the real victim and damager.
        if let Some(recipient) = recipient {
            if recipient.is_effectively_dead() {
                return Ok(());
            }
        } else if let Some(owner) = self.get_owner() {
            match owner.try_read() {
                Ok(owner_guard) => {
                    if owner_guard.is_effectively_dead() {
                        return Ok(());
                    }
                }
                Err(std::sync::TryLockError::WouldBlock) => {}
                Err(std::sync::TryLockError::Poisoned(_)) => {
                    return Err(BodyError::OperationNotSupported);
                }
            }
        } else {
            let state = &self.state;
            if state.current_health <= 0.0 {
                return Ok(());
            }
        }

        let source_id = damage_info.input.source_id;
        if source_id != INVALID_ID {
            if let Some(recipient) = recipient {
                let source_template = |source: &Object| Arc::clone(source.get_template());
                let template = if let Some(source) = borrowed_source(source_id) {
                    Some(source_template(source))
                } else if let Some(registry) = registry {
                    registry.with_object(source_id, source_template)
                } else if recipient.owner_world.is_none() {
                    OBJECT_REGISTRY.with_object(source_id, source_template)
                } else {
                    None
                };
                if let Some(template) = template {
                    // Preserve the attacker's type for script queries after it dies.
                    damage_info.input.source_template = Some(template);
                }
            } else {
                let mut skip_lookup = false;
                if let Some(owner) = self.get_owner() {
                    match owner.try_read() {
                        Ok(guard) if guard.get_id() == damage_info.input.source_id => {
                            damage_info.input.source_template = Some(guard.get_template().clone());
                            skip_lookup = true;
                        }
                        Ok(_) => {}
                        Err(std::sync::TryLockError::WouldBlock) => {
                            skip_lookup = true;
                        }
                        Err(std::sync::TryLockError::Poisoned(_)) => {
                            skip_lookup = true;
                        }
                    }
                }
                if !skip_lookup {
                    if let Some(template) = OBJECT_REGISTRY
                        .with_object(damage_info.input.source_id, |damager_guard| {
                            damager_guard.get_template().clone()
                        })
                    {
                        damage_info.input.source_template = Some(template);
                    }
                }
            }
        }

        let mut amount =
            self.adjust_damage_by_armor(damage_info.input.damage_type, damage_info.input.amount);

        // C++ ActiveBody.cpp:353-488: the damage-type branch, including its
        // lazily read object/contain facts, is owned by generals-sim. The
        // effects below only execute the returned plan.
        let type_continuation = {
            let owner = self.get_owner();
            let mut facts = ActiveBodyDamageTypeFacts {
                body: self,
                recipient,
                owner,
            };
            match generals_sim::object::body_damage::evaluate_active_body_damage_type_branch(
                damage_info.input.damage_type,
                damage_info.input.amount,
                amount,
                damage_info.input.kill,
                &mut facts,
            ) {
                generals_sim::object::body_damage::ActiveBodyDamageTypeDecision::DelegateToHealing => {
                    return self.attempt_healing(damage_info);
                }
                generals_sim::object::body_damage::ActiveBodyDamageTypeDecision::ReturnNoEffect => {
                    return Ok(());
                }
                generals_sim::object::body_damage::ActiveBodyDamageTypeDecision::Continue(cont) => cont,
            }
        };

        match type_continuation.effect {
            generals_sim::object::body_damage::ActiveBodyDamageTypeEffect::Ordinary => {}
            generals_sim::object::body_damage::ActiveBodyDamageTypeEffect::KillPilot(decision) => {
                let source_id = damage_info.input.source_id;
                if let Some(owner) = self.get_owner() {
                    let owner_id = owner
                        .read()
                        .ok()
                        .map(|obj| obj.get_id())
                        .unwrap_or(INVALID_ID);
                    match decision.action {
                        generals_sim::object::body_damage::KillPilotActionDecision::NoVehicle => {}
                        generals_sim::object::body_damage::KillPilotActionDecision::UnmanVehicle => {
                            if let Ok(mut obj) = owner.write() {
                                obj.set_disabled_unmanned();
                                obj.deselect_all();
                                obj.ai_idle();
                                obj.set_team_to_neutral();
                            }
                        }
                        generals_sim::object::body_damage::KillPilotActionDecision::KillMovingRiderChangeVehicle => {
                            if source_id != INVALID_ID {
                                let _ = OBJECT_REGISTRY.with_object_mut(source_id, |damager| {
                                    let _ = OBJECT_REGISTRY.with_object(owner_id, |victim| {
                                        damager.score_the_kill(victim);
                                    });
                                });
                            }
                            let _ = OBJECT_REGISTRY.with_object_mut(owner_id, |vehicle| {
                                vehicle.kill(None, None);
                            });
                        }
                        generals_sim::object::body_damage::KillPilotActionDecision::EvacuateAndKillRider => {
                            let kill_rider = owner
                                .read()
                                .ok()
                                .and_then(|obj| {
                                    obj.get_contain().and_then(|contain| {
                                        contain.lock().ok().and_then(|guard| {
                                            guard.get_contained_objects().first().copied()
                                        })
                                    })
                                });
                            if let Ok(obj) = owner.read() {
                                if let Some(ai) = obj.get_ai() {
                                    if let Ok(mut ai_guard) = ai.lock() {
                                        let mut params = crate::ai::AiCommandParams::new(
                                            crate::ai::AiCommandType::EvacuateInstantly,
                                            CommandSourceType::FromAi,
                                        );
                                        params.int_value = 1;
                                        let _ = ai_guard.execute_command(&params);
                                    }
                                }
                            }
                            if let Some(rider_id) = kill_rider {
                                if source_id != INVALID_ID {
                                    let _ = OBJECT_REGISTRY.with_object_mut(source_id, |damager| {
                                        let _ = OBJECT_REGISTRY.with_object(rider_id, |rider| {
                                            damager.score_the_kill(rider);
                                        });
                                    });
                                }
                                let _ = OBJECT_REGISTRY.with_object_mut(rider_id, |rider| {
                                    rider.kill(None, None);
                                });
                            }
                        }
                    }
                }
                if decision.record_vehicle_sniped {
                    owner_effects::record_neutral_vehicle_sniped();
                }
            }
            generals_sim::object::body_damage::ActiveBodyDamageTypeEffect::KillGarrisoned(
                decision,
            ) => {
                if decision.clearing_admitted {
                    if let Some(owner) = self.get_owner() {
                        if let Ok(obj) = owner.write() {
                            if let Some(contain) = obj.get_contain() {
                                if let Ok(cont) = contain.lock() {
                                    let ids: Vec<ObjectId> =
                                        cont.get_contained_objects().into_owned();
                                    drop(cont);
                                    let mut kills_made = 0i32;
                                    for id in ids {
                                        let occupant_dead = OBJECT_REGISTRY
                                            .with_object(id, |victim| victim.is_effectively_dead())
                                            .unwrap_or(true);
                                        match generals_sim::object::body_damage::evaluate_garrisoned_occupant_kill(
                                            decision.kills_to_make,
                                            kills_made,
                                            occupant_dead,
                                        ) {
                                            generals_sim::object::body_damage::GarrisonedOccupantKillAdmission::Complete => break,
                                            generals_sim::object::body_damage::GarrisonedOccupantKillAdmission::SkipDead => continue,
                                            generals_sim::object::body_damage::GarrisonedOccupantKillAdmission::Kill => {}
                                        }
                                        let source_id = damage_info.input.source_id;
                                        if OBJECT_REGISTRY
                                            .with_object_mut(id, |victim| {
                                                let _ = OBJECT_REGISTRY.with_object_mut(
                                                    source_id,
                                                    |dam| {
                                                        dam.score_the_kill(victim);
                                                    },
                                                );
                                                owner_effects::record_cleared_garrison_for_object(
                                                    victim,
                                                );
                                                victim.kill(None, None);
                                            })
                                            .is_some()
                                        {
                                            kills_made += 1;
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
            generals_sim::object::body_damage::ActiveBodyDamageTypeEffect::Status(decision) => {
                if let Some(owner) = self.get_owner() {
                    if let Ok(mut obj) = owner.write() {
                        obj.do_status_damage(
                            damage_info.input.damage_status_type,
                            decision.frames_to_status_for as f32,
                        );
                    }
                }
            }
            generals_sim::object::body_damage::ActiveBodyDamageTypeEffect::Subdual(plan) => {
                self.state.current_subdual_damage = plan.new_subdual_damage;
                if plan.subdual_state_changed {
                    let _ = self.on_subdual_change(plan.now_subdued);
                }
                if let Some(owner) = self.get_owner() {
                    if let Ok(mut obj) = owner.write() {
                        obj.notify_subdual_damage(plan.armor_adjusted_amount);
                    }
                }
            }
        }

        // C++ ActiveBody.cpp:497-515: scalar application, kill substitution,
        // and the acceptance predicate are ordinary-ActiveBody decisions.
        let ordinary_plan = match generals_sim::object::body_damage::evaluate_ordinary_body_damage(
            generals_sim::object::body_damage::OrdinaryBodyDamageFacts {
                unresistable: damage_info.input.damage_type == DamageType::Unresistable,
                armor_adjusted_amount: amount,
                damage_scalar: self.get_damage_scalar(),
                allow_modifier: type_continuation.allow_modifier,
                already_handled: type_continuation.already_handled,
                kill: damage_info.input.kill,
                current_health: self.get_health(),
                indestructible: false,
                effectively_dead: false,
            },
        ) {
            generals_sim::object::body_damage::OrdinaryBodyDamageDecision::Apply(plan) => {
                Some(plan)
            }
            _ => None,
        };

        if let Some(plan) = ordinary_plan {
            amount = plan.amount;
            let old_state = self.get_damage_state();

            // Do the actual damage
            if plan.apply_health_change {
                self.internal_change_health(plan.health_delta)?;
            }

            let (previous_health, current_health, max_health) = {
                let state = &self.state;
                damage_info.output.actual_damage_dealt = amount;
                damage_info.output.actual_damage_clipped =
                    state.previous_health - state.current_health;
                (
                    state.previous_health,
                    state.current_health,
                    state.max_health,
                )
            };

            let frame_now = world
                .as_ref()
                .map_or_else(current_frame, |world| world.logic_frame());
            let history_tied = self.state.last_damage_timestamp == frame_now
                || self.state.last_damage_timestamp == frame_now.wrapping_sub(1);
            // ActiveBody.cpp:547–570 classifies the exact incoming actor
            // and tests whether the earlier attacker is still registered.
            let source_id = damage_info.input.source_id;
            let is_preferred = |source: &Object| {
                source.is_kind_of(KindOf::Vehicle)
                    || source.is_kind_of(KindOf::Infantry)
                    || source.is_faction_structure()
            };
            let incoming_preferred = if !history_tied {
                None
            } else if let Some(source) = borrowed_source(source_id) {
                Some(is_preferred(source))
            } else if let Some(registry) = registry {
                registry.with_object(source_id, is_preferred)
            } else {
                OBJECT_REGISTRY.with_object(source_id, is_preferred)
            };
            let prior_source = self
                .state
                .last_damage_info
                .as_ref()
                .map(|damage| damage.input.source_id)
                .unwrap_or(INVALID_ID);
            let prior_exists = history_tied
                && registry.map_or_else(
                    || OBJECT_REGISTRY.contains(prior_source),
                    |registry| registry.contains(prior_source),
                );
            self.record_damage_history(damage_info, frame_now, incoming_preferred, prior_exists);

            // C++ ActiveBody.cpp:574–583 notifies the victim from the selected
            // damage history before the authored onDamage callbacks.
            let last_source_id = self
                .state
                .last_damage_info
                .as_ref()
                .map(|info| info.input.source_id)
                .unwrap_or(INVALID_ID);
            if last_source_id != INVALID_ID {
                let player_index = |source: &Object| {
                    source.with_controlling_player(|player| player.get_player_index())
                };
                if let Some(recipient) = recipient {
                    let source_index = if let Some(source) = borrowed_source(last_source_id) {
                        player_index(source)
                    } else if let Some(registry) = registry {
                        registry.with_object(last_source_id, player_index).flatten()
                    } else if recipient.owner_world.is_none() {
                        OBJECT_REGISTRY
                            .with_object(last_source_id, player_index)
                            .flatten()
                    } else {
                        None
                    };
                    if let Some(source_index) = source_index {
                        recipient.with_controlling_player_mut(|player| {
                            player.set_attacked_by_at(source_index, frame_now);
                        });
                    }
                } else if let Some(owner) = self.get_owner() {
                    if let Ok(owner_guard) = owner.try_read() {
                        let source_index = owner_guard.with_controlling_player(|_| {
                            OBJECT_REGISTRY
                                .with_object(last_source_id, player_index)
                                .flatten()
                        });
                        if let Some(Some(source_index)) = source_index {
                            owner_guard.with_controlling_player_mut(|player| {
                                player.set_attacked_by_at(source_index, frame_now)
                            });
                        }
                    }
                }
            }

            if current_health < previous_health {
                self.notify_damage_modules_on_damage(damage_info);
            }

            // Handle damage state change
            let new_state = self.get_damage_state();
            if new_state != old_state {
                self.notify_damage_modules_on_state_change(damage_info, old_state, new_state);
                if let Some(owner) = self.get_owner() {
                    if let Ok(owner_guard) = owner.try_read() {
                        match new_state {
                            BodyDamageType::Damaged => {
                                owner_effects::play_object_template_sound(
                                    &owner_guard,
                                    owner_guard.get_template().get_sound_on_damaged(),
                                );
                            }
                            BodyDamageType::ReallyDamaged => {
                                owner_effects::play_object_template_sound(
                                    &owner_guard,
                                    owner_guard.get_template().get_sound_on_really_damaged(),
                                );
                            }
                            _ => {}
                        }
                    }
                }
            }

            // C++: 25% chance to shout VoiceFear when health crosses yellow.
            if max_health > 0.0
                && (previous_health / max_health) > YELLOW_DAMAGE_PERCENT
                && (current_health / max_health) < YELLOW_DAMAGE_PERCENT
                && current_health > 0.0
                && get_game_logic_random_value(0, 99) < 25
            {
                if let Some(owner) = self.get_owner() {
                    if let Ok(owner_guard) = owner.try_read() {
                        owner_effects::play_voice_fear(&owner_guard);
                    }
                }
            }

            // Check if we died. Object::attempt_damage_with_return also calls
            // handle_death after dropping the body. That caller already holds
            // the object write lock, so try_write fails and death runs once
            // there. A direct body caller does not hold that lock; C++
            // ActiveBody.cpp:641-649 still scores and calls onDie here.
            if current_health <= 0.0 && previous_health > 0.0 {
                if damage_info.input.source_id != INVALID_ID && context.is_none() {
                    let source_id = damage_info.input.source_id;
                    let owner_id = self.owner_id;
                    if source_id == owner_id {
                        if let Some(owner) = self.get_owner() {
                            if let Ok(mut owner_guard) = owner.try_write() {
                                owner_guard.score_self_kill();
                            }
                        }
                    } else {
                        let _ = OBJECT_REGISTRY.with_object_mut(source_id, |damager_guard| {
                            let _ = OBJECT_REGISTRY.with_object(owner_id, |owner_guard| {
                                damager_guard.score_the_kill(owner_guard);
                            });
                        });
                    }
                }
                if let Some(owner) = self.get_owner() {
                    if let Ok(mut owner_guard) = owner.try_write() {
                        owner_guard.handle_death(Some(damage_info));
                        drop(owner_guard);
                        let _ = self.do_damage_fx(damage_info);
                        return Ok(());
                    }
                }
                // The object entry holds the write lock and runs death, then FX.
                return Ok(());
            }
        }

        let _ = self.do_damage_fx(damage_info);

        // Repulsor and friend retaliation run on the Object after this guard
        // drops. try_write/try_read fail while attempt_damage holds the object.

        Ok(())
    }
}
