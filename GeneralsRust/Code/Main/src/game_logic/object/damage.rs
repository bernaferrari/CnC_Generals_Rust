use super::*;

mod application;
mod world_policy;
use application::{ActiveDamageContinuation, HealingContinuation};
pub(in crate::game_logic) use application::{
    BridgeBodyCallbacks, DamageApplication, KillPilotAction, KillPilotContinuation,
};

impl generals_sim::object::body_damage::ActiveBodySpecialDamageHostFacts for Object {
    fn kill_pilot_victim_is_vehicle(&mut self) -> bool {
        self.is_kind_of(crate::game_logic::KindOf::Vehicle)
    }

    fn kill_pilot_rider_change_contain(&mut self) -> bool {
        self.is_combat_cycle_transport
            || self.thing.template.contain_module.kind
                == crate::game_logic::ContainModuleKind::RiderChange
    }

    fn kill_pilot_rider_change_moving(&mut self) -> bool {
        self.status.moving
    }

    fn kill_garrisoned_contain_count(&mut self) -> usize {
        self.building_data
            .as_ref()
            .map(|building| building.garrisoned_units.len())
            .unwrap_or(0)
    }

    fn kill_garrisoned_is_garrisonable(&mut self) -> bool {
        self.is_garrison_contain()
    }

    fn kill_garrisoned_immune_to_clear_building_attacks(&mut self) -> bool {
        self.is_immune_to_clear_building_attacks()
    }

    fn subdual_body_facts(&mut self) -> generals_sim::object::body_damage::SubdualBodyFacts {
        generals_sim::object::body_damage::SubdualBodyFacts {
            subdual_damage_cap: self.subdual_damage_cap,
            current_subdual_damage: self.subdual_damage,
            maximum_health: self.health.maximum,
        }
    }
}

impl Object {
    pub fn take_damage_from(
        &mut self,
        damage: f32,
        source: Option<ObjectId>,
        frame: u32,
        health_events: &mut crate::game_logic::HostHealthEvents,
    ) -> bool {
        self.take_damage_from_with_repulsor_policy(damage, source, frame, health_events, &false)
    }

    /// Superweapon / strike residual: always mutate host HP (and still log for shadow).
    /// Combat fire under DAMAGE_AUTHORITY defers HP to GameWorld writeback; strikes
    /// call this path so host-only update_special_power_strikes still applies damage.
    pub fn take_damage_from_immediate(
        &mut self,
        damage: f32,
        source: Option<ObjectId>,
        frame: u32,
        health_events: &mut crate::game_logic::HostHealthEvents,
    ) -> bool {
        self.take_damage_from_immediate_with_repulsor_policy(
            damage,
            source,
            frame,
            health_events,
            &false,
        )
    }

    /// Host-only field / strike tick with Armor.ini type (force host HP).
    pub fn take_damage_from_immediate_typed(
        &mut self,
        damage: f32,
        source: Option<ObjectId>,
        damage_type: crate::game_logic::combat::DamageType,
        frame: u32,
        health_events: &mut crate::game_logic::HostHealthEvents,
    ) -> bool {
        self.take_damage_from_immediate_typed_with_repulsor_policy(
            damage,
            source,
            damage_type,
            frame,
            health_events,
            &false,
        )
    }

    /// C++ Nuke/Medium/SmallRadiationFieldWeapon tick: DAMAGE_RADIATION + NOT_AIRBORNE.
    /// Weapon.cpp:1351 skips `isSignificantlyAboveTerrain`; Armor.ini then applies
    /// (structures 0%, tanks 50%, aircraft 25%). DeathType is NORMAL, not Detonated.
    pub fn take_radiation_field_tick(
        &mut self,
        damage: f32,
        source: Option<ObjectId>,
        frame: u32,
        health_events: &mut crate::game_logic::HostHealthEvents,
    ) -> bool {
        self.take_radiation_field_tick_with_repulsor_policy(
            damage,
            source,
            frame,
            health_events,
            &false,
        )
    }

    /// Host-only field tick: armor-typed HP + Weapon.ini DeathType.
    /// C++ FireWeaponUpdate poison puddles use DAMAGE_POISON, not UNRESISTABLE.
    pub fn take_damage_from_immediate_typed_death(
        &mut self,
        damage: f32,
        source: Option<ObjectId>,
        damage_type: crate::game_logic::combat::DamageType,
        death_type: crate::game_logic::host_usa_pilot::HostDeathType,
        frame: u32,
        health_events: &mut crate::game_logic::HostHealthEvents,
    ) -> bool {
        self.take_damage_from_immediate_typed_death_with_repulsor_policy(
            damage,
            source,
            damage_type,
            death_type,
            frame,
            health_events,
            &false,
        )
    }

    /// Residual unit splash: leftover Weapon.ini DamageType/DeathType through Armor.ini.
    /// C++ ActiveBody::attemptDamage — not DAMAGE_UNRESISTABLE.
    pub fn take_damage_from_immediate_residual(
        &mut self,
        damage: f32,
        source: Option<ObjectId>,
        damage_type_name: &str,
        death_type_name: &str,
        frame: u32,
        health_events: &mut crate::game_logic::HostHealthEvents,
    ) -> bool {
        self.take_damage_from_immediate_residual_with_repulsor_policy(
            damage,
            source,
            damage_type_name,
            death_type_name,
            frame,
            health_events,
            &false,
        )
    }

    /// Apply damage with host combat DamageType for Armor.ini residual coefficients.
    pub fn take_damage_from_typed(
        &mut self,
        damage: f32,
        source: Option<ObjectId>,
        damage_type: crate::game_logic::combat::DamageType,
        frame: u32,
        health_events: &mut crate::game_logic::HostHealthEvents,
    ) -> bool {
        self.take_damage_from_typed_with_repulsor_policy(
            damage,
            source,
            damage_type,
            frame,
            health_events,
            &false,
        )
    }

    /// Apply damage with Armor.ini type residual and Weapon.ini DeathType on kill.
    pub fn take_damage_from_typed_death(
        &mut self,
        damage: f32,
        source: Option<ObjectId>,
        damage_type: crate::game_logic::combat::DamageType,
        death_type: crate::game_logic::host_usa_pilot::HostDeathType,
        frame: u32,
        health_events: &mut crate::game_logic::HostHealthEvents,
    ) -> bool {
        self.take_damage_from_typed_death_with_repulsor_policy(
            damage,
            source,
            damage_type,
            death_type,
            frame,
            health_events,
            &false,
        )
    }

    /// Typed death with C++ `DamageInfo.m_damageFXOverride` residual.
    /// PoisonedBehavior DoT retakes UNRESISTABLE but plays DAMAGE_POISON FX.
    pub fn take_damage_from_typed_death_fx(
        &mut self,
        damage: f32,
        source: Option<ObjectId>,
        damage_type: crate::game_logic::combat::DamageType,
        death_type: crate::game_logic::host_usa_pilot::HostDeathType,
        fx_override: Option<crate::game_logic::combat::DamageType>,
        frame: u32,
        health_events: &mut crate::game_logic::HostHealthEvents,
    ) -> bool {
        self.take_damage_from_typed_death_fx_with_repulsor_policy(
            damage,
            source,
            damage_type,
            death_type,
            fx_override,
            frame,
            health_events,
            &false,
        )
    }

    /// Apply this impact at the driving world's logic frame, without publishing a clock.
    pub(in crate::game_logic) fn take_damage_from_typed_death_at_frame(
        &mut self,
        damage: f32,
        source: Option<ObjectId>,
        damage_type: crate::game_logic::combat::DamageType,
        death_type: crate::game_logic::host_usa_pilot::HostDeathType,
        frame: u32,
        health_events: &mut crate::game_logic::HostHealthEvents,
    ) -> bool {
        self.take_damage_from_typed_death_at_frame_with_repulsor_policy(
            damage,
            source,
            damage_type,
            death_type,
            frame,
            health_events,
            &false,
        )
    }

    pub(in crate::game_logic) fn take_damage_from_typed_death_fx_at_frame(
        &mut self,
        damage: f32,
        source: Option<ObjectId>,
        damage_type: crate::game_logic::combat::DamageType,
        death_type: crate::game_logic::host_usa_pilot::HostDeathType,
        fx_override: Option<crate::game_logic::combat::DamageType>,
        frame: u32,
        health_events: &mut crate::game_logic::HostHealthEvents,
    ) -> bool {
        self.take_damage_from_typed_death_fx_at_frame_with_repulsor_policy(
            damage,
            source,
            damage_type,
            death_type,
            fx_override,
            frame,
            health_events,
            &false,
        )
    }

    /// Standalone Object calls have no world kill-credit owner; finish immediately.
    /// World combat uses begin_damage_with_context through apply_owned_damage.
    pub(in crate::game_logic) fn take_damage_with_context(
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
    ) -> bool {
        self.take_damage_with_context_with_repulsor_policy(
            damage,
            source,
            damage_type,
            death_type,
            fx_override,
            frame,
            context,
            health_events,
            &false,
            ownership_events,
        )
    }

    pub(in crate::game_logic) fn take_damage_with_context_and_actual_damage(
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
    ) -> (bool, f32) {
        let application = self.begin_damage_with_context(
            damage,
            source,
            damage_type,
            death_type,
            fx_override,
            frame,
            context,
            health_events,
            ownership_events,
        );
        let actual_damage = application.actual_damage_dealt().unwrap_or(0.0);
        let killed = application.finish_standalone(self, context.source(), &false);
        (killed, actual_damage)
    }

    /// Mutate one impact and return its owned synchronous completion.
    pub(in crate::game_logic) fn begin_damage_with_context(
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
    ) -> DamageApplication {
        self.begin_damage_with_context_and_player_effects(
            damage,
            source,
            damage_type,
            death_type,
            fx_override,
            frame,
            context,
            health_events,
            ownership_events,
            |_| {},
        )
    }

    pub(in crate::game_logic) fn begin_damage_with_context_and_player_effects(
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
    ) -> DamageApplication {
        self.begin_damage_with_context_and_effects(
            damage,
            source,
            damage_type,
            death_type,
            fx_override,
            frame,
            context,
            health_events,
            ownership_events,
            player_effects,
            &mut Object::standalone_body_fx,
        )
    }

    pub(in crate::game_logic) fn begin_damage_with_context_and_effects(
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
    ) -> DamageApplication {
        self.begin_damage_with_context_and_effects_with_operation(
            damage,
            source,
            damage_type,
            death_type,
            fx_override,
            frame,
            context,
            health_events,
            ownership_events,
            player_effects,
            body_fx,
            0,
            &mut Default::default(),
            false,
            None,
        )
    }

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

    fn is_host_bridge_member(&self) -> bool {
        self.is_kind_of(KindOf::Bridge)
            || self.is_kind_of(KindOf::BridgeTower)
            || generals_sim::bridge_behavior::is_bridge_or_tower_template(&self.template_name)
    }

    /// C++ KeepObjectDie-style husk so rubble spans/towers stay repairable.
    pub fn convert_bridge_to_rubble_husk(&mut self, frame: u32) {
        self.convert_bridge_to_rubble_husk_with_removal(frame, false);
    }

    pub(in crate::game_logic) fn convert_bridge_to_rubble_husk_with_removal(
        &mut self,
        frame: u32,
        deletion_queued: bool,
    ) {
        if !deletion_queued {
            self.status.destroyed = false;
        }
        self.status.keep_as_rubble = true;
        self.status.effectively_dead = true;
        self.health.current = 0.0;
        self.refresh_model_condition_bits_with_source(None, frame);
    }

    /// C++ rubble heal: leaving BODY_RUBBLE clears effectively-dead.
    pub fn revive_from_bridge_rubble(&mut self) {
        if self.status.keep_as_rubble || self.status.effectively_dead {
            self.status.keep_as_rubble = false;
            self.status.effectively_dead = false;
            self.status.destroyed = false;
        }
    }

    /// C++ AttitudeType residual (Sleep/Passive/Normal/Alert/Aggressive).
    pub fn ai_attitude(&self) -> crate::game_logic::host_strategy_center::HostAiAttitude {
        crate::game_logic::host_strategy_center::HostAiAttitude::from_i8(self.ai_attitude)
    }

    /// Set C++ AttitudeType residual for TurretAI mood matrix.
    pub fn set_ai_attitude(
        &mut self,
        attitude: crate::game_logic::host_strategy_center::HostAiAttitude,
    ) {
        self.ai_attitude = attitude.as_i8();
    }

    /// C++ ImmortalBody templates: SupplyWarehouse/Pile/Dock, FireWallSegment,
    /// ParticleUplink TrailRemnant, GPSScrambler invisible marker.
    /// ImmortalBody.cpp:31-37 never lets HP drop below 1 (unlike Highlander).
    pub fn uses_immortal_body(&self) -> bool {
        if self.firewall_segment {
            return true;
        }
        // Authored Body subclass owns the floor; name peel is only the
        // fallback for unbound host templates.
        if let Some(kind) = self.thing.template.body_kind {
            return kind == crate::game_logic::thing::BodyKind::Immortal;
        }
        let n = self.template_name.to_ascii_lowercase();
        n.contains("supplywarehouse")
            || n.contains("supply_warehouse")
            || n.contains("supplypile")
            || n.contains("supply_pile")
            || n.contains("supplydock")
            || n.contains("supply_dock")
            || n.contains("firewallsegment")
            || n.contains("fire_wall_segment")
            || n.contains("trailremnant")
            || (n.contains("gpsscrambler") && n.contains("marker"))
    }

    /// C++ InactiveBody templates: FireField / PoisonField / RadiationField.
    pub fn is_inactive_body(&self) -> bool {
        if let Some(kind) = self.thing.template.body_kind {
            return kind == crate::game_logic::thing::BodyKind::Inactive;
        }
        if self.uses_inactive_body
            || self.inferno_fire_field
            || self.nuke_radiation_field
            || self.anthrax_toxin_field
        {
            return true;
        }
        let n = self.template_name.to_ascii_lowercase();
        n.contains("firefield") || n.contains("poisonfield") || n.contains("radiationfield")
    }

    /// C++ InactiveBody::attemptDamage — no HP; UNRESISTABLE calls onDie once.
    fn apply_inactive_body_damage(
        &mut self,
        damage_type: crate::game_logic::combat::DamageType,
        death_type: crate::game_logic::host_usa_pilot::HostDeathType,
    ) -> bool {
        if matches!(damage_type, crate::game_logic::combat::DamageType::Healing) {
            return false;
        }
        if matches!(
            damage_type,
            crate::game_logic::combat::DamageType::Unresistable
        ) && !self.inactive_body_die_called
        {
            self.inactive_body_die_called = true;
            self.status.death_type = death_type;
            self.status.destroyed = true;
            self.status.effectively_dead = true;
            return true;
        }
        false
    }

    /// C++ ActiveBody.cpp:501-572 lastDamageInfo: amount>0 or kill, after armor.
    /// Same-or-next-frame overwrites only if new source exists and (old is gone
    /// or new is VEHICLE/INFANTRY/faction structure).
    pub(in crate::game_logic) fn finish_kill_pilot_after_transition(
        &mut self,
        continuation: &KillPilotContinuation,
        health_events: &mut crate::game_logic::HostHealthEvents,
        mut player_effects: impl FnMut(BodyPlayerEffect),
        body_fx: &mut BodyStateFxReceiver<'_>,
    ) {
        assert_eq!(self.id, continuation.victim_id);
        // A yielded event suspends before this callback tail; rebuild after its
        // synchronous OCL. No-event and standalone paths already rebuilt in
        // refresh_model_condition_bits.
        if continuation.rebuild_model_bits_after_transition {
            self.rebuild_model_condition_bits();
        }
        if continuation.action == KillPilotAction::MovingRiderChange {
            self.set_ai_state(
                AIState::Idle,
                continuation.frame,
                &mut crate::game_logic::ObjectAudio::callback(&mut |object, request| {
                    body_fx(object, BodyStateFx::MovementStop(request), None)
                }),
            );
            self.target = None;
            health_events.record_applied_damage(
                self.id,
                if self.health.maximum > 0.0 {
                    self.health.maximum
                } else {
                    self.max_health.max(1.0)
                },
                continuation.source,
                true,
                continuation.damage_type.to_store() as u32,
                crate::game_logic::host_damage_log::BodyHealthObservation {
                    current: self.health.current,
                    maximum: if self.health.maximum > 0.0 {
                        self.health.maximum
                    } else {
                        self.max_health.max(0.0)
                    },
                },
            );
        }
        player_effects(BodyPlayerEffect::NeutralVehicleSniped);
        if continuation.amount > 0.0 || continuation.is_kill {
            let source_template = continuation
                .source_fx
                .as_ref()
                .map(|snapshot| snapshot.name.clone())
                .unwrap_or_default();
            self.stamp_last_damage_cpp_with_observations(
                continuation.source,
                continuation.damage_type,
                continuation.frame,
                continuation.incoming,
                continuation.previous,
                source_template,
            );
            player_effects(BodyPlayerEffect::AttackedBy {
                victim_player: self.owner_player_id,
                selected_source: self.last_damage_source,
            });
        }
        body_fx(
            self,
            BodyStateFx::ArmorDamage {
                damage_type: continuation.fx_type,
                actual_damage: if continuation.is_kill {
                    self.health.current
                } else {
                    continuation.amount.max(0.0)
                },
                frame: continuation.frame,
            },
            continuation.source_fx.as_ref(),
        );
    }

    fn stamp_last_damage_cpp(
        &mut self,
        source: Option<ObjectId>,
        damage_type: crate::game_logic::combat::DamageType,
        frame: u32,
        context: &DamageHitContext,
    ) {
        let (incoming, previous) = context.last_damage_observations();
        let source_template = context
            .source()
            .map(|snapshot| snapshot.name.clone())
            .unwrap_or_default();
        self.stamp_last_damage_cpp_with_observations(
            source,
            damage_type,
            frame,
            incoming,
            previous,
            source_template,
        );
        // Weapon.cpp sets m_sourcePlayerMask before projectile→launcher rewrite.
        // Refresh every impact so Object.cpp radar gating never re-reads sourceID.
        self.last_damage_source_player_mask = context.source_player_mask();
    }

    fn stamp_last_damage_cpp_with_observations(
        &mut self,
        source: Option<ObjectId>,
        damage_type: crate::game_logic::combat::DamageType,
        frame: u32,
        incoming: LastDamageSourceObservation,
        previous: LastDamageSourceObservation,
        source_template: String,
    ) {
        // CPP initializes m_lastDamageTimestamp to UINT_MAX. None represents
        // that initial/unknown older-save state without inventing a frame.
        let timestamp = self.last_damage_timestamp.unwrap_or(u32::MAX);
        let same_or_next = timestamp == frame || timestamp == frame.wrapping_sub(1);
        // CPP copies the entire DamageInfo only on this branch. A raw source
        // ID and a lethal result cannot stand in for current source identity.
        if !same_or_next || (incoming.exists && (!previous.exists || incoming.preferred)) {
            self.last_damage_info_type = Some(damage_type);
            self.last_damage_source = source;
            self.last_damage_source_template = source_template;
            self.last_damage_cleared = false;
            self.last_damage_timestamp = Some(frame);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game_logic::combat::DamageType;
    use crate::game_logic::{KindOf, Team, ThingTemplate};

    fn vehicle(name: &str, id: u32, hp: f32) -> Object {
        let mut tmpl = ThingTemplate::new(name);
        tmpl.set_health(hp);
        tmpl.add_kind_of(KindOf::Vehicle);
        tmpl.add_kind_of(KindOf::Attackable);
        let mut o = Object::new(tmpl, ObjectId(id), Team::USA);
        o.health.current = hp;
        o.health.maximum = hp;
        o
    }

    #[test]
    fn subdual_missile_is_not_hp_unresistable() {
        let mut health_events = crate::game_logic::HostHealthEvents::default();

        // C++ IsSubdualDamage (Damage.h:95-107) + ActiveBody.cpp:471-488.
        // Pre-fix: map_store collapsed SUBDUAL_MISSILE → Unresistable HP.
        let mut tank = vehicle("SubdualTank", 11, 200.0);
        assert!(!tank.take_damage_from_typed(
            80.0,
            None,
            DamageType::SubdualMissile,
            0,
            &mut health_events
        ));
        assert!(
            (tank.health.current - 200.0).abs() < 1e-3,
            "SUBDUAL_MISSILE must not deal HP, got {}",
            tank.health.current
        );
        // TankArmor SUBDUAL_MISSILE residual is 0% — still not Unresistable HP.
        assert!((tank.subdual_damage).abs() < 1e-3);

        // CPP ActiveBody defaults SubdualDamageCap to zero and is immune.
        // Armor's coefficient alone cannot make an unauthored body subduable.
        let mut immune = Object::new(ThingTemplate::new("BareImmune"), ObjectId(13), Team::USA);
        assert_eq!(immune.subdual_damage_cap, 0.0);
        let before_hp = immune.health.current;
        assert!(!immune.take_damage_from_typed(
            40.0,
            None,
            DamageType::SubdualMissile,
            0,
            &mut health_events
        ));
        assert_eq!(immune.health.current, before_hp);
        assert_eq!(immune.subdual_damage, 0.0);

        let mut template = ThingTemplate::new("Bare");
        template.subdual_damage_cap = 100.0;
        let mut bare = Object::new(template, ObjectId(12), Team::USA);
        assert_eq!(bare.subdual_damage_cap, 100.0);
        bare.health.current = 100.0;
        bare.health.maximum = 100.0;
        assert!(!bare.take_damage_from_typed(
            40.0,
            None,
            DamageType::SubdualMissile,
            0,
            &mut health_events
        ));
        assert!((bare.health.current - 100.0).abs() < 1e-3);
        assert!(
            (bare.subdual_damage - 40.0).abs() < 1e-3,
            "default armor SUBDUAL_MISSILE should add subdual, got {}",
            bare.subdual_damage
        );
    }

    #[test]
    fn subdual_vehicle_is_not_hp_unresistable() {
        let mut health_events = crate::game_logic::HostHealthEvents::default();

        // C++ IsSubdualDamage (Damage.h:95-107) + ActiveBody.cpp:471-488.
        // ECMTankVehicleDisabler is SUBDUAL_VEHICLE — accumulate, never HP.
        let mut tank = vehicle("SubdualVehTank", 21, 400.0);
        tank.subdual_damage_cap = 600.0;
        assert!(!tank.take_damage_from_typed(
            24.0,
            None,
            DamageType::SubdualVehicle,
            0,
            &mut health_events
        ));
        assert!(
            (tank.health.current - 400.0).abs() < 1e-3,
            "SUBDUAL_VEHICLE must not deal HP, got {}",
            tank.health.current
        );
        assert!(
            (tank.subdual_damage - 24.0).abs() < 1e-3,
            "TankArmor SUBDUAL_VEHICLE 100% must accumulate, got {}",
            tank.subdual_damage
        );
        assert!(!tank.is_weapons_jammed());
    }

    #[test]
    fn gattling_uses_tank_armor_ten_percent() {
        let mut health_events = crate::game_logic::HostHealthEvents::default();

        // C++ Armor.ini TankArmor GATTLING 10% via ArmorTemplate::adjustDamage.
        // Pre-fix: Gattling collapsed to Bullet (25%) then armor/(armor+100).
        let mut tank = vehicle("GattlingTank", 13, 1000.0);
        tank.thing.template.armor = 100.0;
        let hp0 = tank.health.current;
        tank.take_damage_from_typed(100.0, None, DamageType::Gattling, 0, &mut health_events);
        let dealt = hp0 - tank.health.current;
        assert!(
            (dealt - 10.0).abs() < 0.05,
            "expected TankArmor GATTLING 10 (no armor/(armor+100)), got {dealt}"
        );
    }

    #[test]
    fn take_damage_has_no_invented_scalar_armor_formula() {
        let mut health_events = crate::game_logic::HostHealthEvents::default();

        // C++ ActiveBody.cpp:351, 490-497: adjustDamage then m_damageScalar only.
        // A leftover scalar formula would halve this Explosion hit when armor=100.
        let mut tank = vehicle("ScalarArmorTank", 14, 1000.0);
        tank.thing.template.armor = 100.0;
        let hp0 = tank.health.current;
        tank.take_damage_from_typed(100.0, None, DamageType::Explosive, 0, &mut health_events);
        let dealt = hp0 - tank.health.current;
        assert!(
            (dealt - 100.0).abs() < 0.05,
            "TankArmor default Explosion is 100%; leftover scalar formula would deal 50, got {dealt}"
        );
    }

    #[test]
    fn kill_pilot_splits_rider_change_bike() {
        let mut health_events = crate::game_logic::HostHealthEvents::default();

        // C++ ActiveBody.cpp:365-418 DAMAGE_KILLPILOT RiderChangeContain split.
        let mut moving = vehicle("CombatBike", 21, 150.0);
        moving.is_combat_cycle_transport = true;
        moving.thing.template.contain_module.kind =
            crate::game_logic::ContainModuleKind::RiderChange;
        moving.set_status_moving(true);
        moving.occupants.push(ObjectId(99));
        assert!(moving.take_damage_from_typed(
            1.0,
            None,
            DamageType::KillPilot,
            0,
            &mut health_events
        ));
        assert!(moving.status.destroyed);
        assert!(moving.health.current <= 0.0);
        assert!(!moving.is_unmanned());

        let mut parked = vehicle("CombatBike", 22, 150.0);
        parked.is_combat_cycle_transport = true;
        parked.thing.template.contain_module.kind =
            crate::game_logic::ContainModuleKind::RiderChange;
        parked.set_status_moving(false);
        parked.occupants.push(ObjectId(98));
        assert!(!parked.take_damage_from_typed(
            1.0,
            None,
            DamageType::KillPilot,
            0,
            &mut health_events
        ));
        assert!((parked.health.current - 150.0).abs() < 1e-3);
        assert!(!parked.is_unmanned());
        assert!(parked.occupants.is_empty());
        assert!(parked.rider_change.scuttled_on_frame > 0);

        let mut tank = vehicle("Tank", 23, 200.0);
        assert!(!tank.take_damage_from_typed(
            1.0,
            None,
            DamageType::KillPilot,
            0,
            &mut health_events
        ));
        assert!((tank.health.current - 200.0).abs() < 1e-3);
        assert!(tank.is_unmanned());
        assert_eq!(tank.team, Team::Neutral);
    }

    #[test]
    fn take_damage_applies_host_hp_same_frame() {
        let mut health_events = crate::game_logic::HostHealthEvents::default();

        // C++ ActiveBody::internalChangeHealth (ActiveBody.cpp:1188+).
        let mut tank = vehicle("SameFrameHp", 24, 100.0);
        assert!(!tank.take_damage_from_typed(
            25.0,
            None,
            DamageType::Unresistable,
            0,
            &mut health_events
        ));
        assert!(
            (tank.health.current - 75.0).abs() < 1e-3,
            "the body must update its health in the same frame, got {}",
            tank.health.current
        );
        assert!(tank.take_damage_from_typed(
            80.0,
            None,
            DamageType::Unresistable,
            0,
            &mut health_events
        ));
        assert!(tank.health.current <= 0.0);
        assert!(tank.status.destroyed);
    }

    #[test]
    fn supply_warehouse_and_firewall_use_immortal_body_floor() {
        let mut health_events = crate::game_logic::HostHealthEvents::default();

        // C++ ImmortalBody.cpp:31-37 + CivilianBuilding.ini SupplyWarehouse
        // / FireWallSegment ImmortalBody. Live host take_damage is attemptDamage.
        let mut warehouse = Object::new(
            ThingTemplate::new("SupplyWarehouse"),
            ObjectId(31),
            Team::Neutral,
        );
        warehouse.health.current = 1000.0;
        warehouse.health.maximum = 1000.0;
        assert!(warehouse.uses_immortal_body());
        assert!(!warehouse.take_damage_from_typed(
            50_000.0,
            None,
            DamageType::Explosive,
            0,
            &mut health_events
        ));
        assert!(
            (warehouse.health.current - 1.0).abs() < 1e-3,
            "SupplyWarehouse must stay at 1 HP, got {}",
            warehouse.health.current
        );
        assert!(!warehouse.status.destroyed);
        assert!(!warehouse.take_damage_from_typed(
            99.0,
            None,
            DamageType::Unresistable,
            0,
            &mut health_events
        ));
        assert!((warehouse.health.current - 1.0).abs() < 1e-3);
        assert!(!warehouse.status.destroyed);

        let mut segment = Object::new(
            ThingTemplate::new("FireWallSegment"),
            ObjectId(32),
            Team::China,
        );
        segment.health.current = 50.0;
        segment.health.maximum = 50.0;
        segment.firewall_segment = true;
        assert!(segment.uses_immortal_body());
        assert!(!segment.take_damage_from_typed(
            500.0,
            None,
            DamageType::Explosive,
            0,
            &mut health_events
        ));
        assert!((segment.health.current - 1.0).abs() < 1e-3);
        assert!(!segment.status.destroyed);

        let mut tank = vehicle("AmericaTankCrusader", 33, 400.0);
        assert!(!tank.uses_immortal_body());
        assert!(tank.take_damage_from_typed(
            400.0,
            None,
            DamageType::Unresistable,
            0,
            &mut health_events
        ));
        assert!(tank.status.destroyed);
    }

    fn coeff_armor(
        name: &str,
        dt: generals_sim::damage::DamageType,
        coeff: f32,
    ) -> std::sync::Arc<generals_sim::armor::ArmorDefinitions> {
        let mut row = generals_sim::armor::ArmorTemplate::new();
        row.set_default(1.0);
        row.set_coefficient(dt, coeff);
        let mut catalog = generals_sim::armor::ArmorDefinitions::new();
        catalog.register_template(name, row);
        let admitted = catalog.find_template(name).expect("fixture row admitted");
        assert_eq!(admitted.adjust_damage(dt, 1.0), coeff);
        std::sync::Arc::new(catalog)
    }

    #[test]
    fn healing_applies_armor_coefficient() {
        let mut health_events = crate::game_logic::HostHealthEvents::default();

        // C++ ActiveBody::attemptHealing (ActiveBody.cpp:801) + Armor.cpp:43-55.
        let armor_definitions = coeff_armor(
            "HealHalfArmor",
            generals_sim::damage::DamageType::Healing,
            0.5,
        );
        let mut tmpl = ThingTemplate::new("HealHalf");
        tmpl.armor_definitions = Some(armor_definitions);
        tmpl.set_health(100.0);
        tmpl.add_kind_of(KindOf::Infantry);
        tmpl.armor_sets.push(crate::game_logic::HostArmorSet {
            conditions: 0,
            armor: Some("HealHalfArmor".into()),
            damage_fx: None,
        });
        let mut unit = Object::new(tmpl, ObjectId(41), Team::USA);
        unit.health.current = 40.0;
        unit.health.maximum = 100.0;
        assert!(!unit.take_damage_from_typed(
            20.0,
            None,
            DamageType::Healing,
            0,
            &mut health_events
        ));
        assert!(
            (unit.health.current - 50.0).abs() < 1e-3,
            "HEALING must use armor coeff 0.5 (heal 10), got {}",
            unit.health.current
        );
    }

    #[test]
    fn microwave_is_hp_through_armor_not_subdual() {
        let mut health_events = crate::game_logic::HostHealthEvents::default();

        // C++ Damage.h:63 DAMAGE_MICROWAVE; IsSubdualDamage false (Damage.h:95-107).
        // TankArmor MICROWAVE 0%; HumanArmor default 100%.
        let mut tank = vehicle("MicrowaveTank", 42, 100.0);
        assert!(!tank.take_damage_from_typed(
            40.0,
            None,
            DamageType::Microwave,
            0,
            &mut health_events
        ));
        assert!(
            (tank.health.current - 100.0).abs() < 1e-3,
            "TankArmor MICROWAVE 0% must deal 0 HP, got {}",
            tank.health.current
        );
        assert!(
            tank.subdual_damage.abs() < 1e-3,
            "MICROWAVE must not enter EMP subdual pool, got {}",
            tank.subdual_damage
        );

        let mut inf = ThingTemplate::new("Ranger");
        inf.set_health(100.0);
        inf.add_kind_of(KindOf::Infantry);
        let mut ranger = Object::new(inf, ObjectId(43), Team::USA);
        ranger.health.current = 100.0;
        ranger.health.maximum = 100.0;
        assert!(!ranger.take_damage_from_typed(
            40.0,
            None,
            DamageType::Microwave,
            0,
            &mut health_events
        ));
        assert!(
            (ranger.health.current - 60.0).abs() < 1e-3,
            "infantry MICROWAVE is armor-scaled HP, got {}",
            ranger.health.current
        );
        assert!(ranger.subdual_damage.abs() < 1e-3);

        // Leftover host EMP alias is the same store type (Microwave).
        let mut tank2 = vehicle("EmpAliasTank", 44, 100.0);
        assert!(!tank2.take_damage_from_typed(40.0, None, DamageType::EMP, 0, &mut health_events));
        assert!((tank2.health.current - 100.0).abs() < 1e-3);
        assert!(tank2.subdual_damage.abs() < 1e-3);
    }

    #[test]
    fn status_duration_applies_armor_coefficient() {
        let mut health_events = crate::game_logic::HostHealthEvents::default();

        // C++ ActiveBody.cpp:351 adjustDamage; 460-464 ConvertDurationFromMsecsToFrames
        // on the armor-adjusted msec.
        let armor_definitions = coeff_armor(
            "StatusHalfArmor",
            generals_sim::damage::DamageType::Status,
            0.5,
        );
        let mut tmpl = ThingTemplate::new("StatusHalf");
        tmpl.armor_definitions = Some(armor_definitions);
        tmpl.set_health(100.0);
        tmpl.add_kind_of(KindOf::Vehicle);
        tmpl.armor_sets.push(crate::game_logic::HostArmorSet {
            conditions: 0,
            armor: Some("StatusHalfArmor".into()),
            damage_fx: None,
        });
        let mut o = Object::new(tmpl, ObjectId(45), Team::GLA);
        o.health.current = 100.0;
        o.health.maximum = 100.0;
        let frame = 37; // Explicit standalone STATUS impact frame.
                        // 2000 msec * 0.5 armor = 1000 msec → 30 frames @ 30 FPS.
                        // Avenger-shaped STATUS weapon authors FAERIE_FIRE.
        let context =
            DamageHitContext::with_status(generals_sim::object::ObjectStatusTypes::FaerieFire);
        assert!(!o.take_damage_with_context(
            2000.0,
            None,
            DamageType::Status,
            crate::game_logic::host_usa_pilot::HostDeathType::Normal,
            None,
            frame,
            &context,
            &mut health_events,
            None,
        ));
        assert!((o.health.current - 100.0).abs() < 1e-3);
        assert!(o.is_faerie_fire());
        assert_eq!(o.faerie_fire_until_frame, frame.saturating_add(30));
    }

    #[test]
    fn faerie_fire_repaint_resets_deadline_even_when_shorter() {
        // C++ StatusDamageHelper.cpp:60-68: re-getting the same status resets
        // m_frameToHeal unconditionally; multiple painters do not stack or
        // preserve the longer deadline.
        let mut o = vehicle("FaerieRepaint", 47, 100.0);
        o.do_status_damage("FAERIE_FIRE", 100, 10);
        assert_eq!(o.faerie_fire_until_frame, 110);
        o.do_status_damage("FAERIE_FIRE", 5, 20);
        assert_eq!(o.faerie_fire_until_frame, 25);
        assert!(o.is_faerie_fire());
    }

    #[test]
    fn non_faerie_status_applies_bit_and_expires_on_timer() {
        // C++ StatusDamageHelper.cpp:56-68: ANY authored ObjectStatusTypes bit
        // is set for the duration and cleared when the timer expires.
        let mut o = vehicle("StatusImmobile", 48, 100.0);
        o.do_status_damage("IMMOBILE", 30, 10);
        assert!(o.has_object_status_bit("IMMOBILE"));
        assert_eq!(o.status_damage_heal_frame, 40);
        o.tick_status_damage(39);
        assert!(o.has_object_status_bit("IMMOBILE"));
        o.tick_status_damage(40);
        assert!(!o.has_object_status_bit("IMMOBILE"));
        assert!(o.status_damage_tracked.is_empty());
    }

    #[test]
    fn different_status_clears_previous_tracked_bit() {
        // C++ StatusDamageHelper.cpp:60-63: a different incoming status clears
        // the previously tracked one instead of stacking bits.
        let mut o = vehicle("StatusSwap", 49, 100.0);
        o.do_status_damage("IMMOBILE", 100, 0);
        assert!(o.has_object_status_bit("IMMOBILE"));
        o.do_status_damage("REPULSOR", 60, 10);
        assert!(!o.has_object_status_bit("IMMOBILE"));
        assert!(o.status.repulsor);
        assert_eq!(o.status_damage_tracked, "REPULSOR");
        o.tick_status_damage(70);
        assert!(!o.status.repulsor);
    }

    #[test]
    fn status_none_does_not_hardcode_faerie_fire() {
        let mut health_events = crate::game_logic::HostHealthEvents::default();

        let mut o = vehicle("StatusNone", 46, 100.0);
        assert!(!o.take_damage_from_typed(2000.0, None, DamageType::Status, 0, &mut health_events));
        assert!(!o.is_faerie_fire());
        assert!((o.health.current - 100.0).abs() < 1e-3);
    }

    #[test]
    fn radiation_field_tick_uses_armor_and_skips_airborne() {
        let mut health_events = crate::game_logic::HostHealthEvents::default();

        // C++ NukeRadiationFieldWeapon DamageType RADIATION + NOT_AIRBORNE.
        let armor_definitions = coeff_armor(
            "RadTankArmor",
            generals_sim::damage::DamageType::Radiation,
            0.5,
        );
        let mut tank = vehicle("RadTank", 47, 100.0);
        tank.thing.template.armor_definitions = Some(armor_definitions);
        tank.thing
            .template
            .armor_sets
            .push(crate::game_logic::HostArmorSet {
                conditions: 0,
                armor: Some("RadTankArmor".into()),
                damage_fx: None,
            });
        assert!(!tank.take_radiation_field_tick(20.0, None, 0, &mut health_events));
        assert!(
            (tank.health.current - 90.0).abs() < 1e-3,
            "Radiation must apply armor (50% of 20), got {}",
            tank.health.current
        );

        let mut jet = vehicle("RadJet", 48, 100.0);
        jet.thing.template.armor_definitions = Some(coeff_armor(
            "GroundedAircraftRadiationArmor",
            generals_sim::damage::DamageType::Radiation,
            1.0,
        ));
        jet.thing.template.armor_sets = vec![crate::game_logic::HostArmorSet {
            conditions: 0,
            armor: Some("GroundedAircraftRadiationArmor".into()),
            damage_fx: None,
        }];
        jet.status.airborne_target = true;
        // Weapon.cpp:1351 tests real height, not aircraft/target classification.
        assert!(!jet.take_radiation_field_tick(25.0, None, 0, &mut health_events));
        assert_eq!(
            jet.health.current, 75.0,
            "grounded aircraft flags do not prevent radiation"
        );
        jet.health.current = 100.0;
        jet.set_position(glam::Vec3::new(0.0, 100.0, 0.0));
        assert!(!jet.take_radiation_field_tick(25.0, None, 0, &mut health_events));
        assert!(
            (jet.health.current - 100.0).abs() < 1e-3,
            "NOT_AIRBORNE must skip flying victims, got {}",
            jet.health.current
        );
    }

    #[test]
    fn damage_fx_uses_attacker_veterancy_not_victim() {
        let mut health_events = crate::game_logic::HostHealthEvents::default();

        use crate::game_logic::host_transition_damage_fx::take_dispatched_armor_damage_fx;
        game_engine::common::ini::ini_damage_fx::init_global_damage_fx_store();
        let mut dfx = game_engine::common::ini::ini_damage_fx::DamageFX::new();
        dfx.set_major_minor_fx_at_level(
            game_engine::common::ini::ini_damage_fx::DamageType::Unresistable,
            0,
            Some("FX_RegularHit".into()),
            None,
            0.0,
        );
        dfx.set_major_minor_fx_at_level(
            game_engine::common::ini::ini_damage_fx::DamageType::Unresistable,
            3,
            Some("FX_HeroHit".into()),
            None,
            0.0,
        );
        if let Some(mut store) = game_engine::common::ini::ini_damage_fx::get_damage_fx_store_mut()
        {
            store.add_damage_fx("VetDamageFX".into(), dfx);
        }
        let _ = take_dispatched_armor_damage_fx();
        let mut attacker = vehicle("HeroGun", 82, 100.0);
        attacker.experience.level = crate::game_logic::VeterancyLevel::Heroic;
        let context = DamageHitContext::new(Some(&attacker), None, DamageType::Unresistable);
        let mut victim = vehicle("RookieTank", 83, 200.0);
        victim.experience.level = crate::game_logic::VeterancyLevel::Rookie;
        victim
            .thing
            .template
            .armor_sets
            .push(crate::game_logic::HostArmorSet {
                conditions: 0,
                armor: Some("TankArmor".into()),
                damage_fx: Some("VetDamageFX".into()),
            });
        assert!(!victim.take_damage_with_context(
            20.0,
            Some(ObjectId(82)),
            DamageType::Unresistable,
            crate::game_logic::host_usa_pilot::HostDeathType::Normal,
            None,
            0,
            &context,
            &mut health_events,
            None,
        ));
        let dispatched = take_dispatched_armor_damage_fx();
        assert!(
            dispatched.iter().any(|n| n == "FX_HeroHit"),
            "DamageFX must use attacker (hero) list, got {dispatched:?}"
        );
        assert!(
            !dispatched.iter().any(|n| n == "FX_RegularHit"),
            "must not pick victim Regular list, got {dispatched:?}"
        );
    }

    #[test]
    fn take_damage_dispatches_armor_damage_fx() {
        let mut health_events = crate::game_logic::HostHealthEvents::default();

        // C++ ActiveBody.cpp:653 doDamageFX after attemptDamage.
        use crate::game_logic::host_transition_damage_fx::take_dispatched_armor_damage_fx;
        game_engine::common::ini::ini_damage_fx::init_global_damage_fx_store();
        let mut dfx = game_engine::common::ini::ini_damage_fx::DamageFX::new();
        dfx.set_major_minor_fx(
            game_engine::common::ini::ini_damage_fx::DamageType::Unresistable,
            Some("FX_TestHitSpark".into()),
            None,
            0.0,
        );
        if let Some(mut store) = game_engine::common::ini::ini_damage_fx::get_damage_fx_store_mut()
        {
            store.add_damage_fx("TankDamageFX".into(), dfx);
        }
        let _ = take_dispatched_armor_damage_fx();
        let mut tank = vehicle("FxTank", 61, 200.0);
        tank.thing
            .template
            .armor_sets
            .push(crate::game_logic::HostArmorSet {
                conditions: 0,
                armor: Some("TankArmor".into()),
                damage_fx: Some("TankDamageFX".into()),
            });
        assert!(!tank.take_damage_from_typed(
            20.0,
            None,
            DamageType::Unresistable,
            0,
            &mut health_events
        ));
        let dispatched = take_dispatched_armor_damage_fx();
        assert!(
            dispatched
                .iter()
                .any(|n| n == "TankDamageFX" || n == "FX_TestHitSpark"),
            "armor DamageFX must dispatch, got {dispatched:?}"
        );
    }

    #[test]
    fn take_damage_emits_template_voice_fear_to_supplied_receiver() {
        let mut health_events = crate::game_logic::HostHealthEvents::default();
        let mut template = ThingTemplate::new("FearRanger");
        template.set_health(100.0).add_kind_of(KindOf::Infantry);
        template.voice_fear = Some("RangerVoiceFear".into());
        let mut ranger = Object::new(template, ObjectId(62), Team::USA);
        ranger.health.current = 40.0;
        ranger.owner_player_id = Some(1);
        ranger.set_position(glam::Vec3::new(120.0, 4.0, 80.0));
        let mut audio = Vec::new();
        // The detached Object draws its fear chance from the scoped logic stream.
        let stream = game_engine::common::random_value::SessionRandom::default();
        stream.fix_int(0, 99, 0);
        game_engine::common::random_value::with_session_random(&stream, || {
            let mut receiver = |object: &mut Object,
                                effect,
                                source: Option<
                &crate::game_logic::host_transition_damage_fx::HostDamageFxVictim,
            >| {
                match effect {
                    BodyStateFx::VoiceFear(request) => audio.push(request),
                    effect => Object::standalone_body_fx(object, effect, source),
                }
            };
            let application = ranger.begin_damage_with_context_and_effects(
                20.0,
                Some(ObjectId(77)),
                DamageType::Unresistable,
                crate::game_logic::host_usa_pilot::HostDeathType::Normal,
                None,
                0,
                &DamageHitContext::default(),
                &mut health_events,
                None,
                |_| {},
                &mut receiver,
            );
            assert!(!application.finish_standalone_with_body_fx(
                &mut ranger,
                None,
                &false,
                &mut receiver
            ));
        });
        assert_eq!(ranger.health.current, 20.0);
        assert_eq!(audio.len(), 1);
        assert_eq!(audio[0].event_type, "RangerVoiceFear");
        assert_eq!(audio[0].object_id, None);
        assert_eq!(audio[0].position, Some(glam::Vec3::new(120.0, 4.0, 80.0)));
        assert_eq!(audio[0].player_index, Some(1));
        assert!(ranger
            .take_pending_transition_damage_fx()
            .iter()
            .all(|event| event.audio_name.as_deref() != Some("RangerVoiceFear")));
    }

    #[test]
    fn receiving_damage_marks_player_before_world_callbacks_without_peer_writes() {
        use crate::game_logic::{GameLogic, Player};
        fn world() -> (GameLogic, ObjectId, ObjectId) {
            let mut world = GameLogic::new();
            world.add_player(Player::new(1, Team::USA, "Victim", true));
            world.add_player(Player::new(2, Team::GLA, "Attacker", false));
            let mut template = ThingTemplate::new("AttackedByInfantry");
            template.set_health(100.0).add_kind_of(KindOf::Infantry);
            world.templates.insert(template.name.clone(), template);
            let victim = world
                .create_object_for_player("AttackedByInfantry", 1, glam::Vec3::ZERO)
                .unwrap();
            let attacker = world
                .create_object_for_player("AttackedByInfantry", 2, glam::Vec3::ZERO)
                .unwrap();
            (world, victim, attacker)
        }
        let (mut a, victim, attacker) = world();
        let (mut b, peer_victim, peer_attacker) = world();
        assert_eq!((victim, attacker), (peer_victim, peer_attacker));
        a.frame = 91;
        let context =
            DamageHitContext::new(a.objects.get(&attacker), None, DamageType::Unresistable);
        let mut observed = false;
        let _ = a.apply_owned_damage_with_killer_team_and_after_fx(
            victim,
            10.0,
            Some(attacker),
            DamageType::Unresistable,
            crate::game_logic::host_usa_pilot::HostDeathType::Normal,
            None,
            &context,
            None,
            |owner, _| {
                assert!(owner.get_player(1).unwrap().get_attacked_by(2));
                assert_eq!(owner.get_player(1).unwrap().get_attacked_frame(), 91);
                observed = true;
            },
        );
        assert!(observed);
        assert!(!b.get_player(1).unwrap().get_attacked_by(2));
        // Last-damage selection retains the previous valid source when this
        // same-frame hit supplies none. The marker uses that selected source.
        a.get_player_mut(1).unwrap().attacked_by[2] = false;
        let _ = a.apply_owned_damage(
            victim,
            1.0,
            None,
            DamageType::Unresistable,
            crate::game_logic::host_usa_pilot::HostDeathType::Normal,
            None,
            &context,
        );
        assert!(a.get_player(1).unwrap().get_attacked_by(2));
        // A vanished retained source cannot mark a Player via cached metadata.
        a.get_player_mut(1).unwrap().attacked_by[2] = false;
        a.objects.remove(&attacker);
        let _ = a.apply_owned_damage(
            victim,
            1.0,
            None,
            DamageType::Unresistable,
            crate::game_logic::host_usa_pilot::HostDeathType::Normal,
            None,
            &context,
        );
        assert!(!a.get_player(1).unwrap().get_attacked_by(2));
        b.frame = 7;
        let context = DamageHitContext::new(
            b.objects.get(&peer_attacker),
            None,
            DamageType::Unresistable,
        );
        let _ = b.apply_owned_damage(
            peer_victim,
            1.0,
            Some(peer_attacker),
            DamageType::Unresistable,
            crate::game_logic::host_usa_pilot::HostDeathType::Normal,
            None,
            &context,
        );
        assert_eq!(b.get_player(1).unwrap().get_attacked_frame(), 7);
        // The real hit-only production ingress must use the same receiving
        // completion, never CombatSystem's detached-map fixture executor.
        b.get_player_mut(1).unwrap().attacked_by[2] = false;
        b.frame = 8;
        let weapon = crate::game_logic::Weapon {
            damage: 3.0,
            ..Default::default()
        };
        let projectile = b.combat_system.fire_projectile(
            glam::Vec3::ZERO,
            glam::Vec3::ZERO,
            &weapon,
            peer_attacker,
            Some(peer_victim),
            0.0,
        );
        let before = b.objects[&peer_victim].health.current;
        let retired = b.resolve_projectiles_hits_only();
        assert!(retired.contains(&projectile));
        assert!(b.objects[&peer_victim].health.current < before);
        assert!(b.get_player(1).unwrap().get_attacked_by(2));
        assert_eq!(b.get_player(1).unwrap().get_attacked_frame(), 8);
        assert!(b.resolve_projectiles_hits_only().is_empty());
        assert_eq!(a.get_player(1).unwrap().get_attacked_frame(), 91);
    }

    #[test]
    fn poison_field_tick_infects_and_unresistable_does_not() {
        let mut health_events = crate::game_logic::HostHealthEvents::default();

        // C++ FireWeaponUpdate DAMAGE_POISON → armor + PoisonedBehavior::onDamage.
        let mut unit = Object::new(
            ThingTemplate::new("PoisonInfantry"),
            ObjectId(31),
            Team::USA,
        );
        unit.health.current = 100.0;
        unit.health.maximum = 100.0;
        unit.poisoned_behavior = Some(crate::game_logic::host_poisoned_behavior::HostPoisonedBehaviorData::default());
        assert!(!unit.take_damage_from_immediate_typed_death(
            10.0,
            None,
            DamageType::Toxin,
            crate::game_logic::host_usa_pilot::HostDeathType::PoisonedBeta,
            0,
            &mut health_events
        ));
        let p = unit
            .poisoned_behavior
            .as_ref()
            .expect("field tick must infect");
        assert!(p.is_active());
        assert_eq!(
            p.death_type,
            crate::game_logic::host_usa_pilot::HostDeathType::PoisonedBeta
        );
        assert!((p.poison_damage_amount - 10.0).abs() < 0.01);

        let mut bare = Object::new(ThingTemplate::new("NoPoison"), ObjectId(32), Team::USA);
        bare.health.current = 100.0;
        bare.health.maximum = 100.0;
        bare.take_damage_from_immediate(10.0, None, 0, &mut health_events);
        assert!(bare.poisoned_behavior.is_none());
    }

    #[test]
    fn poison_dot_unresistable_does_not_reinfect() {
        let mut health_events = crate::game_logic::HostHealthEvents::default();

        // C++ PoisonedBehavior::update retakes UNRESISTABLE with POISON FX override.
        let mut unit = Object::new(ThingTemplate::new("DotInfantry"), ObjectId(33), Team::USA);
        unit.health.current = 100.0;
        unit.health.maximum = 100.0;
        unit.poisoned_behavior = Some(crate::game_logic::host_poisoned_behavior::HostPoisonedBehaviorData::default());
        unit.take_damage_from_immediate_typed_death(
            8.0,
            None,
            DamageType::Toxin,
            crate::game_logic::host_usa_pilot::HostDeathType::Poisoned,
            0,
            &mut health_events,
        );
        let amount = unit
            .poisoned_behavior
            .as_ref()
            .unwrap()
            .poison_damage_amount;
        unit.take_damage_from_typed_death_fx(
            8.0,
            None,
            DamageType::Unresistable,
            crate::game_logic::host_usa_pilot::HostDeathType::Poisoned,
            Some(DamageType::Toxin),
            0,
            &mut health_events,
        );
        let p = unit.poisoned_behavior.as_ref().unwrap();
        assert!(p.is_active());
        assert!(
            (p.poison_damage_amount - amount).abs() < 0.01,
            "Unresistable DoT must not refresh poison amount"
        );
    }

    #[test]
    fn dead_keeps_poison_tint_after_duration_elapses() {
        // C++ PoisonedBehavior.cpp:110-117 — stopPoisonedEffects only when
        // duration elapsed AND !isEffectivelyDead(); corpses keep the tint.
        let mut unit = Object::new(ThingTemplate::new("DeadTint"), ObjectId(34), Team::USA);
        unit.poisoned_behavior =
            Some(crate::game_logic::host_poisoned_behavior::HostPoisonedBehaviorData::default());
        unit.poisoned_behavior
            .as_mut()
            .unwrap()
            .start_poisoned_effects(
                10,
                5.0,
                crate::game_logic::host_usa_pilot::HostDeathType::Poisoned,
            );
        let stop = unit
            .poisoned_behavior
            .as_ref()
            .unwrap()
            .poison_overall_stop_frame;
        assert!(stop > 10);
        unit.status.effectively_dead = true;
        unit.health.current = 0.0;
        let _ = unit.tick_poisoned_behavior(stop);
        assert!(
            unit.is_poison_tinted(),
            "effectively-dead must keep poison tint after duration"
        );
    }

    #[test]
    fn last_damage_skips_zero_and_retains_preferred_source_over_projectile() {
        let mut health_events = crate::game_logic::HostHealthEvents::default();
        let mut unit = vehicle("StampTank", 71, 200.0);
        let first = vehicle("PreferredAttacker", 1, 100.0);
        let mut projectile_template = ThingTemplate::new("HistoryProjectile");
        projectile_template.add_kind_of(KindOf::Projectile);
        let projectile = Object::new(projectile_template, ObjectId(2), Team::USA);
        let first_context = DamageHitContext::new(Some(&first), None, DamageType::Unresistable);
        for amount in [0.0, 10.0] {
            assert!(!unit.take_damage_with_context(
                amount,
                Some(first.id),
                DamageType::Unresistable,
                crate::game_logic::host_usa_pilot::HostDeathType::Normal,
                None,
                123,
                &first_context,
                &mut health_events,
                None,
            ));
            if amount == 0.0 {
                assert!(unit.last_damage_source.is_none());
                assert!(unit.last_damage_timestamp.is_none());
            }
        }
        assert_eq!(unit.last_damage_source, Some(first.id));
        assert_eq!(unit.last_damage_timestamp, Some(123));
        let projectile_context =
            DamageHitContext::new(Some(&projectile), None, DamageType::Unresistable)
                .with_last_damage_sources(Some(&projectile), Some(&first));
        assert!(!unit.take_damage_with_context(
            10.0,
            Some(projectile.id),
            DamageType::Unresistable,
            crate::game_logic::host_usa_pilot::HostDeathType::Normal,
            None,
            123,
            &projectile_context,
            &mut health_events,
            None,
        ));
        assert_eq!(
            unit.last_damage_source,
            Some(first.id),
            "CPP retains the preferred attacker over this same-frame projectile"
        );
        assert_eq!(unit.last_damage_timestamp, Some(123));
        assert_eq!(
            unit.health.current, 180.0,
            "history selection never drops damage"
        );
    }

    #[test]
    fn healing_copies_last_damage_info_including_source() {
        let mut health_events = crate::game_logic::HostHealthEvents::default();

        let mut unit = vehicle("HealTank", 72, 200.0);
        unit.health.current = 50.0;
        assert!(!unit.take_damage_from_typed(
            20.0,
            Some(ObjectId(9)),
            DamageType::Healing,
            0,
            &mut health_events
        ));
        assert_eq!(unit.last_damage_source, Some(ObjectId(9)));
        assert!(unit.last_damage_timestamp.is_some());
        assert!(unit.last_healing_timestamp.is_some());
    }

    #[test]
    fn inactive_body_fire_field_ignores_hp_unresistable_dies_once() {
        let mut health_events = crate::game_logic::HostHealthEvents::default();

        let mut field = Object::new(
            ThingTemplate::new("FireFieldSmall"),
            ObjectId(73),
            Team::China,
        );
        field.health.current = 50.0;
        field.health.maximum = 50.0;
        field.uses_inactive_body = true;
        field.status.effectively_dead = true;
        assert!(!field.take_damage_from_typed(
            20.0,
            Some(ObjectId(1)),
            DamageType::Bullet,
            0,
            &mut health_events
        ));
        assert!((field.health.current - 50.0).abs() < 1e-3);
        assert!(!field.status.destroyed);
        assert!(field.take_damage_from_typed(
            1.0,
            Some(ObjectId(1)),
            DamageType::Unresistable,
            0,
            &mut health_events
        ));
        assert!(field.status.destroyed);
        assert!(!field.take_damage_from_typed(
            1.0,
            Some(ObjectId(1)),
            DamageType::Unresistable,
            0,
            &mut health_events
        ));
    }

    #[test]
    fn standalone_stinger_uses_its_own_body() {
        let mut health_events = crate::game_logic::HostHealthEvents::default();

        use crate::game_logic::host_base_defense::{
            HostHiveDamageClass, hive_damage_class_for_type,
        };
        assert_eq!(
            hive_damage_class_for_type(DamageType::Bullet),
            HostHiveDamageClass::PropagateToSlaves
        );
        assert_eq!(
            hive_damage_class_for_type(DamageType::Sniper),
            HostHiveDamageClass::SwallowIfNoSlaves
        );
        let mut tmpl = ThingTemplate::new("GLAStingerSite");
        tmpl.set_health(1000.0);
        tmpl.add_kind_of(KindOf::Structure);
        let mut site = Object::new(tmpl, ObjectId(74), Team::GLA);
        site.health.current = 1000.0;
        site.health.maximum = 1000.0;
        assert!(!site.take_damage_from_typed(
            40.0,
            Some(ObjectId(5)),
            DamageType::Bullet,
            0,
            &mut health_events
        ));
        assert!(site.health.current < 1000.0, "hull takes the hit");

        // Swallow-with-no-slaves is world-owned too: see
        // hive_damage_masks_follow_receiving_body_and_source.
    }

    #[test]
    fn health_box_uses_geometry_not_fixed_twenty() {
        let mut tmpl = ThingTemplate::new("BoxTank");
        tmpl.set_health(400.0);
        tmpl.add_kind_of(KindOf::Vehicle);
        tmpl.geometry_info = crate::game_logic::HostGeometryInfo {
            geom_type: crate::game_logic::HostGeometryType::Box,
            is_small: true,
            height: 10.0,
            major_radius: 13.0,
            minor_radius: 9.0,
            authored: true,
        };
        let tank = Object::new(tmpl, ObjectId(75), Team::USA);
        let (h, w) = tank.get_health_box_dimensions();
        assert!((h - 3.0).abs() < 1e-3);
        assert!(
            (w - 44.0).abs() < 1e-3,
            "width = clamp(13+9,20,150)*2 = 44, got {w}"
        );
        let pos = tank.get_health_box_position();
        assert!(
            (pos.y - 20.0).abs() < 1e-3,
            "y = 0 + height 10 + 10, got {}",
            pos.y
        );
    }

    #[test]
    fn undead_second_life_restores_final_pristine_body_and_model_state() {
        let mut health_events = crate::game_logic::HostHealthEvents::default();

        use crate::game_logic::host_battle_bus::BATTLE_BUS_SECOND_LIFE_MAX_HEALTH;
        use crate::game_logic::host_enum_table_residual::{
            MC_BIT_DAMAGED, MC_BIT_REALLYDAMAGED, MC_BIT_RUBBLE,
        };
        use generals_sim::object::BodyDamageType;
        // C++ UndeadBody:68–85 returns from ActiveBody then fully heals the
        // second life. ActiveBody:1206–1220 recalculates body/model immediately.
        // Use full armor coefficient so first-life HP becomes 1, exercising
        // the damaged→healthy recomputation rather than an already-healthy bus.
        let armor_definitions = coeff_armor(
            "BusSecondLifeStateArmor",
            generals_sim::damage::DamageType::Explosion,
            1.0,
        );
        let mut bus = vehicle("GLAVehicleBattleBus", 96, 50.0);
        bus.thing.template.armor_definitions = Some(armor_definitions);
        bus.install_battle_bus_transport();
        bus.health.maximum = 50.0;
        bus.health.current = 50.0;
        bus.thing
            .template
            .armor_sets
            .push(crate::game_logic::HostArmorSet {
                conditions: 0,
                armor: Some("BusSecondLifeStateArmor".into()),
                damage_fx: None,
            });
        assert_eq!(bus.body_damage_state, BodyDamageType::Pristine);
        assert!(!bus.take_damage_from_typed(
            200.0,
            None,
            DamageType::Explosive,
            0,
            &mut health_events
        ));
        assert!(bus.armor_set_second_life);
        assert_eq!(bus.health.maximum, BATTLE_BUS_SECOND_LIFE_MAX_HEALTH);
        assert_eq!(bus.health.current, BATTLE_BUS_SECOND_LIFE_MAX_HEALTH);
        assert_eq!(bus.body_damage_state, BodyDamageType::Pristine);
        let body_bits =
            (1u128 << MC_BIT_DAMAGED) | (1u128 << MC_BIT_REALLYDAMAGED) | (1u128 << MC_BIT_RUBBLE);
        assert_eq!(bus.model_condition_bits & body_bits, 0);
        assert!(!bus.status.destroyed);
        assert!(!bus.status.effectively_dead);
        assert!(!bus.status.on_die_started);
    }

    #[test]
    fn battle_bus_start_undeath_fx_precedes_ai_idle_and_throw() {
        // C++ BattleBusSlowDeathBehavior.cpp:128-150: doFXObj(m_fxStartUndeath)
        // runs before aiIdle and before scrubVelocity2D/applyShock.
        let mut bus = vehicle("GLAVehicleBattleBus", 97, 50.0);
        bus.install_battle_bus_transport();
        bus.target = Some(ObjectId(4242));
        bus.status.attacking = true;
        bus.movement.velocity = glam::Vec3::new(3.0, 0.0, 4.0);
        let mut seen: Vec<(bool, Option<ObjectId>, bool, glam::Vec3)> = Vec::new();
        bus.start_battle_bus_second_life_with_body_fx(
            10,
            None,
            &mut |object: &mut Object, fx: BodyStateFx, _| {
                if matches!(fx, BodyStateFx::ObjectPhase { .. }) {
                    seen.push((
                        true,
                        object.target,
                        object.status.attacking,
                        object.movement.velocity,
                    ));
                }
            },
        );
        assert_eq!(seen.len(), 1, "StartUndeath FX fires exactly once");
        let (_, target, attacking, velocity) = seen[0];
        assert_eq!(target, Some(ObjectId(4242)), "FX must run before aiIdle");
        assert!(attacking, "FX must run before aiIdle");
        assert_eq!(
            velocity,
            glam::Vec3::new(3.0, 0.0, 4.0),
            "FX must run before physics scrub/throw"
        );
        assert!(bus.target.is_none());
        assert!(bus.armor_set_second_life);
    }

    #[test]
    fn undead_body_intercepts_on_raw_amount_not_post_armor() {
        let mut health_events = crate::game_logic::HostHealthEvents::default();

        // C++ UndeadBody.cpp:58-64 compares damageInfo->in.m_amount PRE-armor.
        // Flame 0.1 vs 50 HP: raw 200 intercepts even though 20 post-armor would not kill.
        let armor_definitions = coeff_armor(
            "BusFlameArmor",
            generals_sim::damage::DamageType::Flame,
            0.1,
        );
        let mut bus = vehicle("GLAVehicleBattleBus", 91, 50.0);
        bus.thing.template.armor_definitions = Some(armor_definitions);
        bus.install_battle_bus_transport();
        bus.health.maximum = 50.0;
        bus.health.current = 50.0;
        bus.thing
            .template
            .armor_sets
            .push(crate::game_logic::HostArmorSet {
                conditions: 0,
                armor: Some("BusFlameArmor".into()),
                damage_fx: None,
            });
        assert!(!bus.take_damage_from_typed(200.0, None, DamageType::Flame, 0, &mut health_events));
        assert!(
            bus.armor_set_second_life,
            "raw 200 >= 50 must start second life despite 0.1 flame armor"
        );
        assert!(bus.is_alive());
    }

    #[test]
    fn undead_body_does_not_intercept_when_raw_below_health() {
        let mut health_events = crate::game_logic::HostHealthEvents::default();

        // >100% coefficient: raw 40 < 50, post-armor 80 would kill — C++ does not intercept.
        let armor_definitions = coeff_armor(
            "BusVulnArmor",
            generals_sim::damage::DamageType::Explosion,
            2.0,
        );
        let mut bus = vehicle("GLAVehicleBattleBus", 92, 50.0);
        bus.thing.template.armor_definitions = Some(armor_definitions);
        bus.install_battle_bus_transport();
        bus.health.maximum = 50.0;
        bus.health.current = 50.0;
        bus.thing
            .template
            .armor_sets
            .push(crate::game_logic::HostArmorSet {
                conditions: 0,
                armor: Some("BusVulnArmor".into()),
                damage_fx: None,
            });
        let killed =
            bus.take_damage_from_typed(40.0, None, DamageType::Explosive, 0, &mut health_events);
        assert!(
            killed,
            "raw 40 < health must not intercept; 2.0 armor should kill"
        );
        assert!(!bus.armor_set_second_life);
    }

    #[test]
    fn highlander_clamps_raw_then_applies_armor() {
        let mut health_events = crate::game_logic::HostHealthEvents::default();

        // C++ HighlanderBody.cpp:33-36: min(raw, health-1) then ActiveBody armor.
        // 999 raw → 49, * 0.25 flame = 12.25, HP 37.75. Post-armor clamp would leave 1.
        let armor_definitions = coeff_armor(
            "TreeFlameArmor",
            generals_sim::damage::DamageType::Flame,
            0.25,
        );
        let mut tree = vehicle("Tree01", 93, 50.0);
        tree.thing.template.armor_definitions = Some(armor_definitions);
        tree.install_highlander_body();
        tree.thing
            .template
            .armor_sets
            .push(crate::game_logic::HostArmorSet {
                conditions: 0,
                armor: Some("TreeFlameArmor".into()),
                damage_fx: None,
            });
        assert!(!tree.take_damage_from_typed(
            999.0,
            None,
            DamageType::Flame,
            0,
            &mut health_events
        ));
        assert!(
            (tree.health.current - 37.75).abs() < 0.05,
            "raw clamp then 0.25 armor must leave 37.75, got {}",
            tree.health.current
        );
        assert!(!tree.status.destroyed);
    }

    #[test]
    fn highlander_over100_coeff_can_die_from_non_unresistable() {
        let mut health_events = crate::game_logic::HostHealthEvents::default();

        // C++ clamps raw only: 40 < 49 so no clamp, *2.0 = 80 kills.
        let armor_definitions = coeff_armor(
            "TreeVulnArmor",
            generals_sim::damage::DamageType::Explosion,
            2.0,
        );
        let mut tree = vehicle("Tree01", 94, 50.0);
        tree.thing.template.armor_definitions = Some(armor_definitions);
        tree.install_highlander_body();
        tree.thing
            .template
            .armor_sets
            .push(crate::game_logic::HostArmorSet {
                conditions: 0,
                armor: Some("TreeVulnArmor".into()),
                damage_fx: None,
            });
        assert!(tree.take_damage_from_typed(
            40.0,
            None,
            DamageType::Explosive,
            0,
            &mut health_events
        ));
        assert!(tree.status.destroyed);
    }

    #[test]
    fn indestructible_bails_before_hp() {
        let mut health_events = crate::game_logic::HostHealthEvents::default();

        // C++ ActiveBody.cpp:329-330: m_indestructible returns before armor/HP.
        let mut o = vehicle("ScriptProp", 95, 100.0);
        o.set_indestructible(true);
        assert!(!o.take_damage_from_typed(
            50.0,
            None,
            DamageType::Explosive,
            0,
            &mut health_events
        ));
        assert!((o.health.current - 100.0).abs() < 1e-3);
        assert!(!o.take_damage_from_typed(
            999.0,
            None,
            DamageType::Unresistable,
            0,
            &mut health_events
        ));
        assert!((o.health.current - 100.0).abs() < 1e-3);
        assert!(!o.status.destroyed);
        o.set_indestructible(false);
        assert!(!o.take_damage_from_typed(
            10.0,
            None,
            DamageType::Unresistable,
            0,
            &mut health_events
        ));
        assert!((o.health.current - 90.0).abs() < 1e-3);
    }
}

#[cfg(test)]
#[path = "damage_context_tests.rs"]
mod damage_context_tests;
