//! DeliverPayloadAIUpdate delivery → dive callbacks → parent movement.
//! Sim owns flight state. The receiving world dispatches effects and installs movement.
use generals_game_domain::math::PortableMath as _;
use super::*;
use crate::game_logic::special_power_strikes::HostSpecialPowerStrikeRegistryMainExt;

impl GameLogic {
    pub(crate) fn update_a10_strike_flights_with_effects(
        &mut self,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        use crate::game_logic::combat::DamageType;
        const START_DIVE_SOUND: &str = "StartDive";
        use crate::game_logic::special_power_strikes::{
            A10_MISSILE_PRIMARY_DAMAGE, A10_MISSILE_PRIMARY_RADIUS, A10_PAYLOAD_TEMPLATE,
            A10_VULCAN_PRIMARY_DAMAGE, A10_VULCAN_PRIMARY_RADIUS,
        };

        // Preserve the receiving registered visitation order. This is not a
        // claim that the Main residual implements C++'s sleepy-update heap.
        // Retain identities, not Objects: a callback may retire/reuse an ID.
        let flights: Vec<_> = self
            .objects
            .registered()
            .filter(|(_, object)| object.aircraft.flights.a10_strike_transport.is_some() && object.is_alive())
            .map(|(id, object)| (*id, object.display.visual_draw_identity_token.clone()))
            .collect();
        for (id, identity) in flights {
            // Another flight's callbacks may already have retired this actor.
            let Some(object) = self.objects.get(&id).filter(|o| {
                o.is_alive()
                    && std::sync::Arc::ptr_eq(&o.display.visual_draw_identity_token, &identity)
            }) else {
                continue;
            };
            let delivery = self
                .special_ops
                .deliveries
                .a10_strike
                .delivery_for_transport(id)
                .ok_or_else(|| {
                    generals_sim::GameLogicError::Configuration(format!(
                        "Unbound A10 transport {id:?}"
                    ))
                })?;
            // A historical ID is not permission to run another actor's lifetime.
            if !self
                .special_ops.deliveries.a10_strike
                .transport_lifetime_matches(delivery, id, &identity)
            {
                continue;
            }
            let same_actor = |object: &crate::game_logic::Object| {
                std::sync::Arc::ptr_eq(&object.display.visual_draw_identity_token, &identity)
            };
            let Some(data) = &object.aircraft.flights.a10_strike_transport else { continue };
            if data.delay_until.is_some_and(|deadline| {
                self.timing.frame.wrapping_sub(deadline) >= (1_u32 << 31)
            }) {
                continue;
            }

            // DeliveringState runs before the dive body and parent AI update.
            // The interval is admitted once; each item is counted only after
            // its synchronous constructor/configuration attempt has returned.
            let Some(attempts) = self.objects.get_mut(&id).and_then(|object| {
                let position = object.get_position();
                object
                    .aircraft.flights.a10_strike_transport
                    .as_mut()
                    .map(|data| data.begin_visible_payload_interval(self.timing.frame, position))
            }) else {
                continue;
            };
            for _ in 0..attempts {
                let Some(owner) =
                    self.objects
                        .get(&id)
                        .filter(|o| same_actor(o))
                        .and_then(|object| {
                            object
                                .aircraft.flights.a10_strike_transport
                                .as_ref()
                                .filter(|data| data.missiles_remaining() != 0)
                                .map(|_| object.owner_player_id)
                        })
                else {
                    break;
                };
                // C++ selects the current controller's default Team before
                // newObject. No faction or ambient-owner substitution.
                let payload = owner.and_then(|owner| {
                    self.create_object_for_player_with_effects(
                        A10_PAYLOAD_TEMPLATE,
                        owner,
                        Vec3::ZERO,
                        None,
                        presentation_effects,
                    )
                });
                if let Some(payload_id) = payload {
                    assert!(
                        self.special_ops.deliveries.a10_strike
                            .bind_missile(delivery, id, payload_id),
                        "new A10 missile must bind exactly once to its source delivery"
                    );
                    // newObject may synchronously change the producer. Read
                    // its current transform and target AFTER that callback.
                    let facts = self.objects.get(&id).filter(|o| same_actor(o))
                        .and_then(|object| object.aircraft.flights.a10_strike_transport.as_ref().map(|data| {
                            let slot = data.next_payload_bone();
                            let drop = crate::game_logic::host_a10_strike_drop_log::a10_weapon_a_world_pos(
                                object.get_position(), object.get_orientation(), slot);
                            (drop, data.target, object.velocity_per_tick(), object.get_orientation())
                        }));
                    if let Some((drop, target, inherited_velocity, yaw)) = facts {
                        let velocity =
                            crate::game_logic::host_a10_strike_drop_log::a10_missile_fire_velocity(
                                drop,
                                target,
                                inherited_velocity,
                            );
                        if let Some(payload) = self.objects.get_mut(&payload_id) {
                            payload.work.producer_id = Some(id);
                            payload.effects.payload.a10_strike_missile = true;
                            let _ = payload;
                            if self.set_owned_object_position_with_effects(
                                payload_id,
                                drop - velocity,
                                self.timing.frame,
                                presentation_effects,
                            ) && let Some(payload) = self.objects.get_mut(&payload_id)
                            {
                                payload.set_orientation_with_partition_owner(
                                    yaw,
                                    &mut self.partition_manager,
                                );
                                payload.set_velocity_per_tick(velocity);
                                let _ = payload.set_smart_bomb_target(target);
                            }
                        }
                    } else {
                        // Do not leave an unconfigured actor when a callback
                        // retired the original producer during newObject.
                        let _ = self.mark_object_for_destruction_with_effects(
                            payload_id,
                            None,
                            presentation_effects,
                        );
                    }
                }
                assert!(
                    self.special_ops.deliveries.a10_strike
                        .complete_visible_payload_attempt(delivery, id)
                );
                let Some(data) = self
                    .objects
                    .get_mut(&id)
                    .filter(|o| same_actor(o))
                    .and_then(|object| object.aircraft.flights.a10_strike_transport.as_mut())
                else {
                    break;
                };
                data.complete_visible_payload_attempt();
                let exhausted = data.missiles_remaining() == 0;
                if exhausted {
                    self.special_ops.deliveries.a10_strike
                        .note_transport_payload_exhausted(delivery, id);
                }
            }

            // Bounded borrowed dive phase. No movement is published before
            // its cue/weapon callbacks. Keep only owned continuation facts.
            let Some((dive, cue)) = self
                .objects
                .get_mut(&id)
                .filter(|o| same_actor(o))
                .and_then(|object| {
                    let position = object.get_position();
                    let velocity = object.velocity_per_tick();
                    let cue = object
                        .thing()
                        .template
                        .draw.receiving_client_template
                        .as_ref()
                        .and_then(|template| template.per_unit_sound_event(START_DIVE_SOUND))
                        .filter(|name| !name.is_empty())
                        .map(str::to_owned);
                    let data = object.aircraft.flights.a10_strike_transport.as_mut()?;
                    let dive = data.advance_dive(self.timing.frame, position, velocity);
                    let cue = cue.filter(|_| dive.start_dive).map(|cue| (cue, position));
                    Some((dive, cue))
                })
            else {
                continue;
            };
            if let Some((cue, position)) = cue {
                self.queue_audio_event(
                    crate::game_logic::AudioEventRequest::new(&cue)
                        .with_position(position)
                        .with_priority(160),
                );
            }
            if let Some(mut position) = dive.strafe {
                position.y = self.raw_terrain_ground_height_at(position);
                if self.objects.get(&id).filter(|o| same_actor(o)).is_some() {
                    let (damage, hits, destroyed) = self
                        .apply_radius_damage_from_source_with_effects(
                            id,
                            Some(id),
                            position,
                            A10_VULCAN_PRIMARY_DAMAGE,
                            A10_VULCAN_PRIMARY_RADIUS,
                            DamageType::Bullet,
                            presentation_effects,
                        )?;
                    if let Some(strike) = self.special_ops.deliveries.a10_strike.delivery_strike_id(delivery) {
                        self.special_ops.special_power_strikes.credit_live_a10_delivery_impact(
                            strike, damage, hits, destroyed, false, position,
                        );
                    }
                }
            }

            // AIUpdateInterface follows delivery and dive effects. Reborrow
            // the same actual actor after callbacks, including changed pose,
            // target and velocity. The vertical helper is evaluated on a local
            // enum solely for its numeric result; canonical state advanced once.
            let transport_step = self
                .objects
                .get_mut(&id)
                .filter(|o| same_actor(o) && o.is_alive())
                .and_then(|object| {
                    let position = object.get_position();
                    let current_velocity = object.velocity_per_tick();
                    let data = object.aircraft.flights.a10_strike_transport.as_mut()?;
                    Some(data.advance_after_dive(dive, position, current_velocity))
                });
            let Some((next, velocity, at_exit)) = transport_step else {
                continue;
            };
            // C++ parent AI movement installs the pose synchronously before
            // physics velocity/orientation are finalized. Run the pose
            // continuation through this receiving GameLogic so trigger and
            // Team callbacks cannot follow stale Object attachments.
            if !self.set_owned_object_position_with_effects(
                id,
                next,
                self.timing.frame,
                presentation_effects,
            ) {
                continue;
            }
            // Position callbacks may retire or replace this ID. Do not apply
            // the old lifetime's velocity/orientation or exit action to its
            // replacement.
            let Some(object) = self
                .objects
                .get_mut(&id)
                .filter(|object| same_actor(object) && object.is_alive())
            else {
                continue;
            };
            object.set_velocity_per_tick(velocity);
            if velocity.length_squared() > 1e-6 {
                object.set_orientation_with_partition_owner(
                    velocity.z.p_atan2(velocity.x),
                    &mut self.partition_manager,
                );
            }
            if at_exit {
                self.special_ops.deliveries.a10_strike.note_transport_exit(delivery, id);
                let _ = self.mark_object_for_destruction_with_effects(id, None, presentation_effects);
            }
        }

        self.reconcile_receiving_a10_delivery_actors();
        let missiles: Vec<_> = self
            .objects
            .registered()
            .filter(|(_, object)| object.effects.payload.a10_strike_missile && object.is_alive())
            .map(|(id, object)| (*id, object.display.visual_draw_identity_token.clone()))
            .collect();
        for (id, identity) in missiles {
            let same_actor = |object: &crate::game_logic::Object| {
                std::sync::Arc::ptr_eq(&object.display.visual_draw_identity_token, &identity)
            };
            // Validate the lifetime before steering can mutate a replacement.
            if !self.objects.get(&id).is_some_and(|object| {
                same_actor(object) && object.effects.payload.a10_strike_missile && object.is_alive()
            }) {
                continue;
            }
            let delivery = self
                .special_ops
                .deliveries
                .a10_strike
                .delivery_for_missile(id)
                .ok_or_else(|| {
                    generals_sim::GameLogicError::Configuration(format!(
                        "Unbound A10 missile {id:?}"
                    ))
                })?;
            let aim = self
                .special_ops
                .deliveries
                .a10_strike
                .delivery_strike_id(delivery)
                .and_then(|strike| self.special_ops.special_power_strikes.get(strike))
                .map(|strike| strike.target_position);
            if let Some(aim) = aim.filter(|_| self.rules.motion_rules.enhanced()) {
                self.steer_strike_missile(id, aim, presentation_effects);
            }
            let Some(position) = self.objects.get(&id)
                .filter(|object| same_actor(object) && object.effects.payload.a10_strike_missile && object.is_alive())
                .map(|object| object.get_position() + object.velocity_per_tick())
            else {
                continue;
            };
            if !self.set_owned_object_position_with_effects(id, position, self.timing.frame, presentation_effects) {
                continue;
            }
            self.trace_rocket(id.0, position, A10_MISSILE_PRIMARY_DAMAGE);
            if let Some(mut epicenter) = self.struck_ground(position) {
                // Where it met the ground, not where the tick ended.
                let step = self.objects.get(&id).map_or(Vec3::ZERO, |o| o.velocity_per_tick());
                if step.y < 0. {
                    let past = ((position.y - epicenter.y) / step.y).clamp(0., 1.);
                    epicenter = (position - step * past).with_y(epicenter.y);
                }
                let (damage, hits, destroyed) = self.apply_radius_damage_from_source_with_effects(
                    id,
                    None,
                    epicenter,
                    A10_MISSILE_PRIMARY_DAMAGE,
                    A10_MISSILE_PRIMARY_RADIUS,
                    DamageType::Explosive,
                    presentation_effects,
                )?;
                let _ = self.dispatch_fx_list_at_host_position_with_effects("FX_A10ThunderboltMissileExplosion", epicenter, presentation_effects);
                let _ = self.weapons.combat_particles.spawn(
                    CombatParticleKind::DeathExplosion,
                    position,
                    self.timing.frame,
                    Some(id),
                    None,
                );
                self.reconcile_receiving_a10_delivery_actors();
                if self.special_ops.deliveries.a10_strike.note_missile_impact(delivery, id) {
                    let final_wave = self.special_ops.deliveries.a10_strike.delivery_is_final(delivery);
                    if let Some(strike) = self.special_ops.deliveries.a10_strike.delivery_strike_id(delivery) {
                        self.special_ops.special_power_strikes.credit_live_a10_delivery_impact(
                            strike, damage, hits, destroyed, final_wave, epicenter,
                        );
                    }
                    if final_wave {
                        let _ = self
                            .special_ops.deliveries.a10_strike
                            .complete_delivery_if_final(delivery);
                    }
                }
                // Impact callbacks may have retired the original missile.
                // Never destroy another lifetime merely because its ID matches.
                if self.objects.get(&id).is_some_and(same_actor) {
                    let _ = self.mark_object_for_destruction_with_effects(
                        id,
                        None,
                        presentation_effects,
                    );
                }
            }
        }
        self.finish_ready_a10_deliveries();
        Ok(())
    }

    /// Reconcile only delivery capability receipts against the actual owner.
    /// No damage or synthetic final impact is admitted by this sweep.
    fn reconcile_receiving_a10_delivery_actors(&mut self) {
        for delivery in self.special_ops.deliveries.a10_strike.delivery_ids() {
            for transport in self.special_ops.deliveries.a10_strike.delivery_transport_ids(delivery) {
                let capable = self.objects.get(&transport).is_some_and(|object| {
                    self.special_ops.deliveries.a10_strike.transport_lifetime_matches(
                        delivery,
                        transport,
                        &object.display.visual_draw_identity_token,
                    ) && object.is_alive()
                        && object
                            .aircraft.flights.a10_strike_transport
                            .as_ref()
                            .is_some_and(|data| data.missiles_remaining() != 0)
                });
                if !capable {
                    self.special_ops.deliveries.a10_strike
                        .note_transport_exit(delivery, transport);
                }
            }
            for missile in self.special_ops.deliveries.a10_strike.delivery_missile_ids(delivery) {
                let active = self
                    .objects
                    .get(&missile)
                    .is_some_and(|object| object.is_alive() && object.effects.payload.a10_strike_missile);
                if !active {
                    self.special_ops.deliveries.a10_strike
                        .note_missile_retired_without_impact(delivery, missile);
                }
            }
        }
    }

    fn finish_ready_a10_deliveries(&mut self) {
        self.reconcile_receiving_a10_delivery_actors();
        for delivery in self.special_ops.deliveries.a10_strike.finalizable_deliveries() {
            if let Some(Some(strike)) = self
                .special_ops.deliveries.a10_strike
                .complete_delivery_if_final(delivery)
            {
                self.special_ops.special_power_strikes
                    .finish_live_a10_delivery_without_more_effects(strike);
            }
        }
    }
}

#[test]
fn unbound_a10_missile_reports_configuration_error_before_steering() -> Result<(), &'static str> {
    use crate::game_logic::{KindOf, Team, ThingTemplate};

    let mut world = GameLogic::new();
    let name = "UnboundA10Missile";
    let mut missile = ThingTemplate::new(name);
    missile.add_kind_of(KindOf::Projectile).set_health(40.0);
    world.definitions.templates.insert(name.into(), missile);
    let id = world
        .create_object(name, Team::USA, Vec3::new(10.0, 20.0, 80.0))
        .ok_or("missile creation failed")?;
    let object = world.host_object_mut(id).ok_or("missing missile")?;
    object.effects.payload.a10_strike_missile = true;
    let position = object.get_position();
    assert!(matches!(
        world.update_a10_strike_flights(),
        Err(generals_sim::GameLogicError::Configuration(message)) if message.contains("Unbound A10 missile")
    ));
    assert_eq!(
        world
            .host_object(id)
            .ok_or("missile retired")?
            .get_position(),
        position
    );
    Ok(())
}
