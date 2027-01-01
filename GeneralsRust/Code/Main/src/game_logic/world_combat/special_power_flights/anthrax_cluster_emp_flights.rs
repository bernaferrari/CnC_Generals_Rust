//! Anthrax, cluster mine and EMP flights plus frenzy markers.

use generals_game_domain::math::PortableMath as _;
use crate::game_logic::host_deliver_payload::{CargoDelivery, CargoPayload};
use super::*;

fn anthrax_object_authors_gamma_die(def: &crate::assets::ObjectDefinition) -> bool {
    def.behavior_modules.iter().any(|m| {
        (m.class_name.eq_ignore_ascii_case("FireWeaponWhenDeadBehavior")
            && m.attribute("DeathWeapon")
                .is_some_and(|v| v.to_ascii_lowercase().contains("gamma")))
            || (m.class_name.eq_ignore_ascii_case("CreateObjectDie")
                && m.attribute("CreationList")
                    .is_some_and(|v| v.to_ascii_lowercase().contains("gamma")))
            || (m.class_name.eq_ignore_ascii_case("FXListDie")
                && m.attribute("DeathFX")
                    .is_some_and(|v| v.to_ascii_lowercase().contains("gamma")))
    })
}

fn anthrax_object_has_any_die_payload_module(def: &crate::assets::ObjectDefinition) -> bool {
    def.behavior_modules.iter().any(|m| {
        m.class_name.eq_ignore_ascii_case("FireWeaponWhenDeadBehavior")
            || m.class_name.eq_ignore_ascii_case("CreateObjectDie")
            || m.class_name.eq_ignore_ascii_case("FXListDie")
    })
}

impl GameLogic {
    /// Whether an Anthrax Bomb payload resolves to the Gamma variant.
    /// Admitted INI bombs follow authored die modules, ToxinGeneral role, and
    /// owner gamma upgrades; template-name matching is restricted to bare
    /// fixtures without `receiving_object_definition`.
    fn anthrax_bomb_is_gamma(&self, bomb: &Object) -> bool {
        if let Some(def) = bomb
            .get_template()
            .modules
            .receiving_object_definition
            .as_deref()
        {
            if anthrax_object_authors_gamma_die(def) {
                return true;
            }
            if anthrax_object_has_any_die_payload_module(def) {
                return false;
            }
            if let Some(producer) = bomb.work.producer_id.and_then(|pid| self.objects.get(&pid)) {
                if producer
                    .get_template()
                    .modules
                    .receiving_object_definition
                    .is_some()
                    && producer.plays(crate::game_logic::Role::ToxinGeneral)
                {
                    return true;
                }
                if let Some(pid) = self.player_owner_for_host_object(producer)
                    && let Some(player) = self.roster.players.get(&pid)
                    && player
                        .completed_upgrades
                        .iter()
                        .chain(player.unlocked_sciences.iter())
                        .any(|name| {
                            crate::game_logic::host_toxin_tractor::is_anthrax_gamma_upgrade_name(
                                name,
                            )
                        })
                {
                    return true;
                }
            }
            return false;
        }
        bomb.identity
            .template_name
            .to_ascii_lowercase()
            .contains("gamma")
    }
    #[cfg(test)]
    pub fn update_anthrax_bomb_flights(&mut self) -> generals_sim::GameLogicResult<()> {
        self.update_anthrax_bomb_flights_with_effects(
            &mut crate::game_logic::ScriptPresentationEffects::default(),
        )
    }

    pub(crate) fn update_anthrax_bomb_flights_with_effects(
        &mut self,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        use crate::game_logic::combat::DamageType;
        use crate::game_logic::host_anthrax_bomb_flight::anthrax_payload_drop_pos;
        use crate::game_logic::special_power_strikes::{
            ANTHRAX_BOMB_IMPACT_DAMAGE, ANTHRAX_BOMB_IMPACT_RADIUS,
        };

        let (tids, payloads) = self.collect_delivery_flight_objects(
            Self::BIT_ANTHRAX_BOMB,
            |object| matches!(object.cargo_payload(), Some(CargoPayload::Anthrax(_))),
            |object| object.effects.payload.anthrax_bomb_payload,
        );
        let mut drops: Vec<(
            Team,
            Option<u32>,
            Vec3,
            ObjectId,
            crate::game_logic::host_anthrax_bomb_flight::AnthraxBombPayloadTier,
            Vec3,
            Vec3,
        )> = Vec::new();
        let mut leave = Vec::new();
        for id in tids {
            let Some(o) = self.objects.get_mut(&id) else {
                continue;
            };
            let pos = o.get_position();
            let Some(delivery) = o.aircraft.flights.cargo_delivery.as_mut() else {
                continue;
            };
            let CargoPayload::Anthrax(tier) = delivery.payload else {
                continue;
            };
            delivery.flight.fill_missing_bounds(self.battle.bounds.world_min, self.battle.bounds.world_max);
            let target = delivery.flight.target;
            let step = delivery.advance(pos);
            let new_pos = step.position;
            let vel = step.velocity;
            let at_exit = step.off_map;
            let should_drop = step.drop_payload;
            let _ = delivery;
            if should_drop {
                o.kill_delivery_radius_decal();
            }
            let _ = o;
            if !self.set_owned_object_position_with_effects(id, new_pos, self.timing.frame, presentation_effects) {
                continue;
            }
            let Some(o) = self.objects.get_mut(&id) else { continue };
            o.set_velocity_per_tick(vel);
            o.movement.target_position = None;
            if vel.length_squared() > 1e-6 {
                o.set_orientation_with_partition_owner(
                    vel.z.p_atan2(vel.x),
                    &mut self.partition_manager,
                );
            }
            if should_drop {
                let team = o.team;
                // C++ ObjectCreationList.cpp:437 creates the payload with the
                // same owner as the transport; its exact controller is that
                // owner residual.
                let owner_player_id = o.owner_player_id;
                let producer = o.work.producer_id.unwrap_or(id);
                drops.push((team, owner_player_id, target, producer, tier, new_pos, vel));
            }
            if at_exit {
                leave.push(id);
            }
        }
        for id in leave {
            self.mark_object_for_destruction_with_effects(id, None, presentation_effects)?;
        }
        for (team, owner_player_id, target, producer, tier, plane_pos, plane_vel) in drops {
            let bomb = tier.bomb();
            let drop_pos = anthrax_payload_drop_pos(plane_pos);
            // C++ ObjectCreationList.cpp:437: `newObject(payloadTmpl, owner)` —
            // the bomb joins the controlling player's default Team, not a
            // faction-label lookup.
            if let Some(bid) = self.create_object_for_owner_or_team_with_effects(
                bomb,
                team,
                owner_player_id,
                drop_pos,
                None,
                presentation_effects,
            ) {
                if let Some(o) = self.objects.get_mut(&bid) {
                    o.work.producer_id = Some(producer);
                    o.release_payload(SpawnedPayloadKind::AnthraxBomb, target, plane_vel);
                }
                self.special_ops.deliveries.anthrax_bomb.record_drop();
            }
        }

        let bombs = payloads.after_release(self);
        let mut destroy = Vec::new();
        for id in bombs {
            let (pos, producer, team) = {
                let Some(o) = self.objects.get_mut(&id) else {
                    continue;
                };
                let mut p = o.get_position();
                p.y += o.velocity_per_tick().y;
                let _ = o;
                if !self.set_owned_object_position_with_effects(id, p, self.timing.frame, presentation_effects) {
                    continue;
                }
                let Some(o) = self.objects.get(&id) else { continue };
                (p, o.work.producer_id, o.team)
            };
            if let Some(impact) = self.struck_ground(pos) {
                let _ = self.apply_fuel_air_radius_damage_with_effects(
                    id,
                    producer,
                    team,
                    impact,
                    ANTHRAX_BOMB_IMPACT_DAMAGE,
                    ANTHRAX_BOMB_IMPACT_RADIUS,
                    DamageType::Explosive,
                    presentation_effects,
                )?;
                // C++ FireOCL OCL_PoisonFieldAnthraxBomb / AnthraxGammaBomb.
                let src = producer.unwrap_or(id);
                let gamma = self
                    .objects
                    .get(&id)
                    .is_some_and(|o| self.anthrax_bomb_is_gamma(o));
                let toxin_object = if gamma {
                    crate::game_logic::special_power_strikes::ANTHRAX_TOXIN_OBJECT_NAME_GAMMA
                } else {
                    crate::game_logic::special_power_strikes::ANTHRAX_TOXIN_OBJECT_NAME
                };
                let _ = self.special_ops.special_power_strikes.spawn_toxin_field_with_params(
                    src,
                    team,
                    impact,
                    self.timing.frame,
                    0,
                    crate::game_logic::special_power_strikes::ANTHRAX_TOXIN_DAMAGE_PER_TICK,
                    crate::game_logic::special_power_strikes::ANTHRAX_TOXIN_RADIUS,
                    crate::game_logic::special_power_strikes::ANTHRAX_TOXIN_TICK_INTERVAL_FRAMES,
                    crate::game_logic::special_power_strikes::ANTHRAX_TOXIN_DURATION_FRAMES,
                    toxin_object,
                );
                // C++ AnthraxBomb death audio residuals on the live path:
                // FXListDie DeathFX = FX_AnthraxBomb (WeaponObjects.ini
                // AnthraxBomb ModuleTag_09) and the spawned
                // PoisonFieldAnthraxBomb SoundAmbient = AnthraxPoolAmbientLoop.
                // The registry fallback path queues both via the strike plan;
                // live delivery must not skip them.
                self.queue_audio_event(
                    AudioEventRequest::new(
                        crate::game_logic::special_power_strikes::HostSuperweaponKind::AnthraxBomb
                            .impact_audio(),
                    )
                    .with_position(impact)
                    .with_priority(200),
                );
                self.queue_audio_event(
                    AudioEventRequest::new(
                        crate::game_logic::special_power_strikes::ANTHRAX_TOXIN_AUDIO,
                    )
                    .with_position(impact)
                    .with_priority(150),
                );
                self.special_ops.deliveries.anthrax_bomb.record_toxin_field();
                let _ = self.dispatch_fx_list_at_host_position_with_effects(if gamma { "FX_AnthraxGammaBomb" } else { "FX_AnthraxBomb" }, impact, presentation_effects);
                let _ = self.weapons.combat_particles.spawn(
                    CombatParticleKind::DeathExplosion,
                    pos,
                    self.timing.frame,
                    Some(id),
                    None,
                );
                self.special_ops.deliveries.anthrax_bomb.record_detonation();
                destroy.push(id);
            }
        }
        for id in destroy {
            self.mark_object_for_destruction_with_effects(id, None, presentation_effects)?;
        }
        Ok(())
    }

    pub(crate) fn spawn_sneak_attack_tunnel_start_with_effects(
        &mut self,
        team: Team,
        owner_player_id: Option<u32>,
        position: Vec3,
        placement_angle: f32,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> Option<ObjectId> {
        use generals_sim::sneak_attack::SNEAK_ATTACK_TUNNEL_START_TEMPLATE;
        let sid = self.create_object_for_owner_or_team_with_effects(
            SNEAK_ATTACK_TUNNEL_START_TEMPLATE,
            team,
            owner_player_id,
            position,
            None,
            presentation_effects,
        )?;
        let frame = self.timing.frame;
        if let Some(o) = self.objects.get_mut(&sid) {
            o.effects.area_effect.sneak_tunnel_start = true;
            o.set_orientation_with_partition_owner(placement_angle, &mut self.partition_manager);
            if o.life.native_lifecycle.is_none()
                && o.thing().template.modules.native_lifecycle_definitions.is_none()
                && o.thing().template.modules.receiving_object_definition.is_none()
                && o.life.demise.lifetime_update.is_none()
            {
                // Retail SneakAttackTunnelStart LifetimeUpdate is 5000 ms (150 frames @ 30 Hz).
                o.life.demise.lifetime_update = Some(
                    generals_sim::object::lifetime::LifetimeTimer::from_delay_frames(frame, 150),
                );
            }
        }
        Some(sid)
    }

    /// C++ SUPERWEAPON_ClusterMines ChinaJetCargoPlane + ClusterMinesBomb.
    pub fn spawn_cluster_mines_flight(
        &mut self,
        source_id: ObjectId,
        target: Vec3,
    ) -> Option<ObjectId> {
        self.spawn_cluster_mines_flight_with_effects(
            source_id,
            target,
            &mut crate::game_logic::ScriptPresentationEffects::default(),
        )
    }

    pub(crate) fn spawn_cluster_mines_flight_with_effects(
        &mut self,
        source_id: ObjectId,
        target: Vec3,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> Option<ObjectId> {
        use crate::game_logic::host_mines::{CLUSTER_MINES_BOMB_TEMPLATE, CLUSTER_MINES_OCL_TRANSPORT};
        use crate::game_logic::{KindOf, ThingTemplate};

        // C++ ObjectCreationList.cpp:264 (DeliverPayloadNugget::create):
        // SUPERWEAPON_ClusterMines is a DeliverPayload nugget, so the owner
        // Team comes from the invoker's EXACT controlling player
        // (`getControllingPlayer()->getDefaultTeam()`), never a faction-label
        // lookup (ambiguous with two same-faction players). As in C++ lines
        // 258-262 a missing primary creates nothing, and a dangling controller
        // fails closed like the leaflet/daisy siblings. An ownerless source
        // keeps the legacy team-only fallback: retail invokers always have a
        // controlling player, which C++ dereferences unconditionally.
        let (team, source_owner_player_id) = {
            let source = self.objects.get(&source_id)?;
            let owner_player_id = if source.owner_player_id.is_some() {
                Some(self.player_owner_for_host_object(source)?)
            } else {
                None
            };
            (source.team, owner_player_id)
        };
        let source_pos = self
            .objects
            .get(&source_id)
            .map(|o| o.get_position())
            .unwrap_or(target);
        // C++ CREATE_AT_EDGE_NEAR_SOURCE: TerrainLogic::findClosestEdgePoint(owner).
        let mut edge = self.closest_map_edge_point(source_pos);
        edge.y = 150.0;
        let dx = target.x - edge.x;
        let dz = target.z - edge.z;
        if self.definitions.object_content.receiving_module_content.is_some() {
            // Materialize the receiving definitions before the factory's map skip
            // check; a bare fallback would discard authored gameplay modules.
            if !self.ensure_host_spawn_template(CLUSTER_MINES_OCL_TRANSPORT)
                || !self.ensure_host_spawn_template(CLUSTER_MINES_BOMB_TEMPLATE)
            {
                return None;
            }
        } else {
            if !self.definitions.templates.contains_key(CLUSTER_MINES_OCL_TRANSPORT) {
                let mut t = ThingTemplate::new(CLUSTER_MINES_OCL_TRANSPORT);
                t.set_health(600.0)
                    .add_kind_of(KindOf::Aircraft)
                    .add_kind_of(KindOf::Vehicle);
                self.definitions.templates
                    .insert(CLUSTER_MINES_OCL_TRANSPORT.to_string(), t);
            }
            if !self.definitions.templates.contains_key(CLUSTER_MINES_BOMB_TEMPLATE) {
                let mut t = ThingTemplate::new(CLUSTER_MINES_BOMB_TEMPLATE);
                t.set_health(50.0).add_kind_of(KindOf::Projectile);
                self.definitions.templates
                    .insert(CLUSTER_MINES_BOMB_TEMPLATE.to_string(), t);
            }
        }
        // C++ ObjectCreationList.cpp:360: the transport is created on the
        // invoker's controlling player's default Team (`newObject(ttn, owner)`).
        let tid = self.create_object_for_owner_or_team_with_effects(
            CLUSTER_MINES_OCL_TRANSPORT,
            team,
            source_owner_player_id,
            edge,
            None,
            presentation_effects,
        )?;
        if let Some(o) = self.objects.get_mut(&tid) {
            o.note_producer(source_id);
            o.status.airborne_target = true;
            o.aircraft.flights.cargo_delivery = Some(Box::new(CargoDelivery::start(
                edge, target, self.battle.bounds.world_min, self.battle.bounds.world_max, CargoPayload::ClusterMines,
            )));
            o.set_orientation_with_partition_owner(dz.p_atan2(dx), &mut self.partition_manager);
        }
        self.special_ops.deliveries.cluster_mines.record_transport();
        // C++ OCLSpecialPower::doSpecialPowerAtLocation → base createViewObject.
        // Retail SuperweaponClusterMines ViewObjectRange 250 / Duration 30000ms.
        let _ = self.create_special_power_view_object_at_with_effects(
            source_id,
            target,
            crate::game_logic::host_mines::CLUSTER_MINES_VIEW_OBJECT_RANGE,
            crate::game_logic::host_mines::CLUSTER_MINES_VIEW_OBJECT_DURATION_FRAMES,
            presentation_effects,
        );
        let _ = self.create_delivery_radius_decal_with_effects(
            tid,
            target,
            crate::game_logic::host_mines::CLUSTER_MINES_DELIVERY_DECAL_RADIUS,
            presentation_effects,
        );
        Some(tid)
    }

    pub fn update_cluster_mines_flights(&mut self) -> generals_sim::GameLogicResult<()> {
        self.update_cluster_mines_flights_with_effects(
            &mut crate::game_logic::ScriptPresentationEffects::default(),
        )
    }

    pub(crate) fn update_cluster_mines_flights_with_effects(
        &mut self,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        use crate::game_logic::host_mines::CLUSTER_MINES_BOMB_TEMPLATE;
        use generals_sim::delivery_flight::cluster_mines_payload_drop_pos;

        let (tids, payloads) = self.collect_delivery_flight_objects(
            Self::BIT_CLUSTER_MINES_FLIGHT,
            |object| object.cargo_payload() == Some(CargoPayload::ClusterMines),
            |object| object.effects.payload.cluster_mines_bomb,
        );
        let mut drops: Vec<(Team, Option<u32>, Vec3, ObjectId, Vec3, Vec3)> = Vec::new();
        let mut leave = Vec::new();
        for id in tids {
            let Some(o) = self.objects.get_mut(&id) else {
                continue;
            };
            let pos = o.get_position();
            let Some(delivery) = o.aircraft.flights.cargo_delivery.as_mut() else {
                continue;
            };
            if delivery.payload != CargoPayload::ClusterMines {
                continue;
            }
            delivery.flight.fill_missing_bounds(self.battle.bounds.world_min, self.battle.bounds.world_max);
            let target = delivery.flight.target;
            let step = delivery.advance(pos);
            let _ = delivery;
            if step.drop_payload {
                o.kill_delivery_radius_decal();
            }
            let _ = o;
            if !self.set_owned_object_position_with_effects(id, step.position, self.timing.frame, presentation_effects) {
                continue;
            }
            let Some(o) = self.objects.get_mut(&id) else { continue };
            o.set_velocity_per_tick(step.velocity);
            if step.velocity.length_squared() > 1e-6 {
                o.set_orientation_with_partition_owner(
                    step.velocity.z.p_atan2(step.velocity.x),
                    &mut self.partition_manager,
                );
            }
            if step.drop_payload {
                let team = o.team;
                // C++ ObjectCreationList.cpp:437 creates the payload with the
                // same owner as the transport; its exact controller is that
                // owner residual.
                let owner_player_id = o.owner_player_id;
                let producer = o.work.producer_id.unwrap_or(id);
                drops.push((team, owner_player_id, target, producer, pos, step.velocity));
            }
            if step.off_map {
                leave.push(id);
            }
        }
        for id in leave {
            self.mark_object_for_destruction_with_effects(id, None, presentation_effects)?;
        }
        for (team, owner_player_id, target, producer, plane_pos, plane_vel) in drops {
            use crate::game_logic::host_mines::apply_cluster_mines_drop_variance;
            let target = apply_cluster_mines_drop_variance(target, &self.timing.logic_random);
            let drop_pos = cluster_mines_payload_drop_pos(plane_pos);
            // C++ ObjectCreationList.cpp:437: `newObject(payloadTmpl, owner)` —
            // the bomb joins the controlling player's default Team, not a
            // faction-label lookup.
            if let Some(bid) = self.create_object_for_owner_or_team_with_effects(
                CLUSTER_MINES_BOMB_TEMPLATE,
                team,
                owner_player_id,
                drop_pos,
                None,
                presentation_effects,
            ) {
                if let Some(o) = self.objects.get_mut(&bid) {
                    o.work.producer_id = Some(producer);
                    o.release_payload(SpawnedPayloadKind::ClusterMinesBomb, target, plane_vel);
                }
                self.special_ops.deliveries.cluster_mines.record_drop();
            }
        }

        let bombs = payloads.after_release(self);
        let mut destroy = Vec::new();
        for id in bombs {
            let (pos, team) = {
                let Some(o) = self.objects.get_mut(&id) else {
                    continue;
                };
                let mut p = o.get_position();
                p.y += o.velocity_per_tick().y;
                let _ = o;
                if !self.set_owned_object_position_with_effects(id, p, self.timing.frame, presentation_effects) {
                    continue;
                }
                let Some(o) = self.objects.get(&id) else { continue };
                (p, o.team)
            };
            if let Some(impact) = self.struck_ground(pos) {
                // C++ GenerateMinefieldBehavior::placeMines uses the behavior's
                // own object (the bomb) both as producer and as the owner source:
                // `obj->getControllingPlayer()->getDefaultTeam()`.  Keeping the
                // bomb here preserves the launch player even when its transport
                // is already gone; never substitute the transport/invoker link.
                let mines = self.place_cluster_mines_unvaried_with_effects(
                    team,
                    impact,
                    Some(id),
                    Some(id),
                    presentation_effects,
                );

                self.special_ops.deliveries.cluster_mines
                    .record_minefield(mines.len() as u32);
                let _ = self.dispatch_fx_list_at_host_position_with_effects("WeaponFX_ClusterMineImpact", impact, presentation_effects);
                let _ = self.weapons.combat_particles.spawn(
                    CombatParticleKind::DeathExplosion,
                    pos,
                    self.timing.frame,
                    Some(id),
                    None,
                );
                destroy.push(id);
            }
        }
        for id in destroy {
            self.mark_object_for_destruction_with_effects(id, None, presentation_effects)?;
        }
        Ok(())
    }

    /// C++ SUPERWEAPON_EMPPulse ChinaJetCargoPlane + EMPPulseBomb.
    /// C++ OCL_EMPPulseEffectSpheroids CreateObject EMPPulseEffectSpheroid.
    pub(crate) fn spawn_emp_pulse_spheroid_with_effects(
        &mut self,
        position: Vec3,
        producer: ObjectId,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> Option<ObjectId> {
        use crate::game_logic::host_emp_pulse::{
            EMP_PULSE_EFFECT_SPHEROID, EMP_SPHEROID_LIFETIME_FRAMES,
        };
        use crate::game_logic::{KindOf, ThingTemplate};

        // C++ ObjectCreationList.cpp:1302-1305 (GenericObjectCreationNugget::
        // reallyCreate): OCL_EMPPulseEffectSpheroids is a CreateObject nugget,
        // so the spheroid owner is the source object's EXACT controlling
        // player (`getControllingPlayer()->getDefaultTeam()`), never a
        // faction-label lookup (ambiguous with two same-faction players). A
        // missing source object creates nothing, matching the landed
        // deliver-payload siblings, and a dangling controller fails closed.
        // An ownerless source keeps the legacy team-only fallback: retail
        // producers always have a controlling player.
        let (team, source_owner_player_id) = {
            let source = self.objects.get(&producer)?;
            let owner_player_id = if source.owner_player_id.is_some() {
                Some(self.player_owner_for_host_object(source)?)
            } else {
                None
            };
            (source.team, owner_player_id)
        };
        if !self.definitions.templates.contains_key(EMP_PULSE_EFFECT_SPHEROID) {
            let mut t = ThingTemplate::new(EMP_PULSE_EFFECT_SPHEROID);
            t.add_kind_of(KindOf::Immobile)
                .set_health(1.0)
                .set_cost(0, 0);
            self.definitions.templates
                .insert(EMP_PULSE_EFFECT_SPHEROID.to_string(), t);
        }
        // C++ ObjectCreationList.cpp:1345: `newObject(tmpl, debrisOwner)` —
        // the spheroid joins the controlling player's default Team.
        let sid = self.create_object_for_owner_or_team_with_effects(
            EMP_PULSE_EFFECT_SPHEROID,
            team,
            source_owner_player_id,
            position,
            None,
            presentation_effects,
        )?;
        let mut fallback_expiry = None;
        if let Some(o) = self.objects.get_mut(&sid) {
            o.effects.area_effect.emp_pulse_spheroid = true;
            o.work.producer_id = Some(producer);
            if !o.has_native_emp_update() {
                fallback_expiry = Some(self.timing.frame.saturating_add(EMP_SPHEROID_LIFETIME_FRAMES));
                o.effects.area_effect.emp_pulse_spheroid_expires_frame = fallback_expiry;
            }
            o.display.visuals.visual_draw_state_revision = o.display.visuals.visual_draw_state_revision.wrapping_add(1);
        }
        self.note_emp_spheroid_expiry(fallback_expiry);
        self.special_ops.tactical_powers.emp_pulses.record_spheroid_spawn();
        self.special_ops.deliveries.emp_pulse.record_spheroid();
        Some(sid)
    }

    /// C++ EMPUpdate::doDisableAttack EMPSparks on each disabled victim drawable.
    pub fn spawn_emp_sparks_on_victim(
        &mut self,
        victim_id: ObjectId,
        disabled_duration_frames: u32,
        particle_owner: &mut dyn crate::game_logic::combat_particles::ParticleBindingAccess,
    ) {
        self.spawn_emp_sparks_with_template(
            victim_id,
            disabled_duration_frames,
            crate::game_logic::host_emp_pulse::EMP_SPHEROID_DISABLE_FX,
            0.001,
            particle_owner,
        );
    }

    pub(in crate::game_logic) fn spawn_emp_sparks_with_template(
        &mut self,
        victim_id: ObjectId,
        disabled_duration_frames: u32,
        template: &str,
        sparks_per_cubic_foot: f32,
        particle_owner: &mut dyn crate::game_logic::combat_particles::ParticleBindingAccess,
    ) {
        use crate::game_logic::combat_particles::CombatParticleKind;
        use crate::game_logic::host_emp_pulse::{
            emp_spark_dome_clamp, emp_spark_initial_delay,
            emp_spark_lifetime, emp_spark_z,
        };
        use crate::game_logic::HostGeometryType;

        let Some(victim) = self.objects.get(&victim_id) else {
            return;
        };
        let pos = victim.get_position();
        let yaw = victim.get_orientation();
        let geom = *victim.geometry_info();
        let height = geom.max_height_above_position();
        let footprint = match geom.geom_type {
            HostGeometryType::Sphere | HostGeometryType::Cylinder => {
                let radius = geom.bounding_circle_radius();
                std::f32::consts::PI * (radius * radius)
            }
            HostGeometryType::Box => 4.0 * geom.major_radius * geom.minor_radius,
        };
        let volume = footprint * height.min(10.0);
        let count = game_engine::base_type::real_to_int_ceil(sparks_per_cubic_foot * volume)
            .max(15);
        let lifetime = emp_spark_lifetime(disabled_duration_frames);
        let frame = self.timing.frame;
        let is_shrouded = self.host_fx_object_is_shrouded(victim_id.0);
        for _ in 0..count {
            let mut offset =
                crate::game_logic::host_hero_abilities::disable_fx_footprint_offset(
                    &geom,
                    &self.timing.logic_random,
                );
            offset.y = emp_spark_z(height, &self.timing.logic_random);
            offset = emp_spark_dome_clamp(offset, height);
            // C++ EMPUpdate.cpp:294-312: draw initial delay from the logic RNG
            // unconditionally for every spark so headless/shrouded runs advance
            // the logic seed identically to full client builds.
            let initial_delay = emp_spark_initial_delay(&self.timing.logic_random);
            let Some(pid) = self
                .weapons.combat_particles
                .attach_named_to_object_local_with_visibility(
                    victim_id,
                    pos,
                    yaw,
                    offset,
                    frame,
                    template,
                    CombatParticleKind::DisableFx,
                    Some(lifetime),
                    is_shrouded,
                    particle_owner,
                )
            else {
                continue;
            };
            #[cfg(feature = "game_client")]
            self.weapons.combat_particles
                .set_emp_spark_delay(pid, initial_delay, particle_owner);
            #[cfg(not(feature = "game_client"))]
            let _ = initial_delay;
            self.special_ops.unit_abilities.hero_abilities
                .record_disable_fx_until(pid, frame.saturating_add(lifetime));
            #[cfg(test)] {
            self.observations.combat.supw_patriot_emp_sparks_spawned =
                self.observations.combat.supw_patriot_emp_sparks_spawned.saturating_add(1);
            }
        }
    }

    pub(crate) fn note_emp_spheroid_expiry(&mut self, deadline: Option<u32>) {
        if let Some(deadline) = deadline {
            self.special_ops.tactical_powers.emp_pulses.note_fallback_expiry(deadline);
        }
    }

    #[cfg(test)]
    pub fn update_emp_pulse_spheroids(&mut self) -> generals_sim::GameLogicResult<()> {
        self.update_emp_pulse_spheroids_with_effects(
            &mut crate::game_logic::ScriptPresentationEffects::default(),
        )
    }

    pub(crate) fn update_emp_pulse_spheroids_with_effects(
        &mut self,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        let frame = self.timing.frame;
        self.apply_due_emp_pulse_disables_with_effects(presentation_effects);

        if !self.special_ops.tactical_powers.emp_pulses.take_due_fallback_expiry(frame) {
            return Ok(());
        }
        // Keep the roster order on expiry frames. Deleted or replaced
        // spheroids can leave an early deadline but never an expired object.
        let mut next_expiry = None::<u32>;
        let due: Vec<ObjectId> = self
            .objects
            .registered()
            .filter_map(|(id, object)| {
                if !object.effects.area_effect.emp_pulse_spheroid {
                    return None;
                }
                let expiry = object.effects.area_effect.emp_pulse_spheroid_expires_frame?;
                if expiry <= frame {
                    return Some(*id);
                }
                next_expiry = Some(next_expiry.map_or(expiry, |next| next.min(expiry)));
                None
            })
            .collect();
        self.note_emp_spheroid_expiry(next_expiry);
        for id in due {
            if let Some(o) = self.objects.get_mut(&id) {
                {
                    o.internal_change_health(-o.active_body_ledger.health.current);
                }
                o.status.destroyed = true;
                o.status.effectively_dead = true;
                o.effects.area_effect.emp_pulse_spheroid = false;
            }
            self.special_ops.tactical_powers.emp_pulses.remove_spheroid(id);
            if let Err(error) = self.mark_object_for_destruction_with_effects(id, None, presentation_effects) {
                self.note_emp_spheroid_expiry(Some(frame));
                return Err(error);
            }
        }
        Ok(())
    }

    pub(crate) fn spawn_emp_pulse_flight_with_effects(
        &mut self,
        source_id: ObjectId,
        target: Vec3,
        player_id: u32,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> Option<ObjectId> {
        use crate::game_logic::host_emp_pulse::{EMP_PULSE_BOMB_TEMPLATE, EMP_PULSE_OCL_TRANSPORT};
        use crate::game_logic::{KindOf, ThingTemplate};

        // C++ ObjectCreationList.cpp:264 (DeliverPayloadNugget::create):
        // SUPERWEAPON_EMPPulse is a DeliverPayload nugget, so the owner Team
        // comes from the invoker's EXACT controlling player
        // (`getControllingPlayer()->getDefaultTeam()`), never a faction-label
        // lookup (ambiguous with two same-faction players). As in C++ lines
        // 258-262 a missing primary creates nothing, and a dangling controller
        // fails closed like the leaflet/daisy siblings. An ownerless source
        // keeps the legacy team-only fallback: retail invokers always have a
        // controlling player, which C++ dereferences unconditionally. The
        // caller-passed `player_id` stays on the flight data for the disable
        // residual; ownership is the primary object's controller per C++.
        let (team, source_owner_player_id) = {
            let source = self.objects.get(&source_id)?;
            let owner_player_id = if source.owner_player_id.is_some() {
                Some(self.player_owner_for_host_object(source)?)
            } else {
                None
            };
            (source.team, owner_player_id)
        };
        let source_pos = self
            .objects
            .get(&source_id)
            .map(|o| o.get_position())
            .unwrap_or(target);
        // C++ CREATE_AT_EDGE_NEAR_SOURCE: TerrainLogic::findClosestEdgePoint(owner).
        let mut edge = self.closest_map_edge_point(source_pos);
        edge.y = 150.0;
        let dx = target.x - edge.x;
        let dz = target.z - edge.z;
        if !self.definitions.templates.contains_key(EMP_PULSE_OCL_TRANSPORT) {
            let mut t = ThingTemplate::new(EMP_PULSE_OCL_TRANSPORT);
            t.set_health(600.0)
                .add_kind_of(KindOf::Aircraft)
                .add_kind_of(KindOf::Vehicle);
            self.definitions.templates
                .insert(EMP_PULSE_OCL_TRANSPORT.to_string(), t);
        }
        if !self.definitions.templates.contains_key(EMP_PULSE_BOMB_TEMPLATE) {
            let mut t = ThingTemplate::new(EMP_PULSE_BOMB_TEMPLATE);
            t.set_health(50.0).add_kind_of(KindOf::Projectile);
            self.definitions.templates
                .insert(EMP_PULSE_BOMB_TEMPLATE.to_string(), t);
        }
        // C++ ObjectCreationList.cpp:360: the transport is created on the
        // invoker's controlling player's default Team (`newObject(ttn, owner)`).
        let tid = self.create_object_for_owner_or_team_with_effects(
            EMP_PULSE_OCL_TRANSPORT,
            team,
            source_owner_player_id,
            edge,
            None,
            presentation_effects,
        )?;
        if let Some(o) = self.objects.get_mut(&tid) {
            o.note_producer(source_id);
            o.status.airborne_target = true;
            o.aircraft.flights.cargo_delivery = Some(Box::new(CargoDelivery::start(
                edge, target, self.battle.bounds.world_min, self.battle.bounds.world_max, CargoPayload::EmpPulse { player_id, caster_id: source_id.0 },
            )));
            o.set_orientation_with_partition_owner(dz.p_atan2(dx), &mut self.partition_manager);
        }
        self.special_ops.deliveries.emp_pulse.record_transport();
        let _ = self.create_delivery_radius_decal_with_effects(
            tid,
            target,
            crate::game_logic::host_emp_pulse::EMP_PULSE_DELIVERY_DECAL_RADIUS,
            presentation_effects,
        );
        Some(tid)
    }

    #[cfg(test)]
    pub fn update_emp_pulse_flights(&mut self) -> generals_sim::GameLogicResult<()> {
        self.update_emp_pulse_flights_with_effects(
            &mut crate::game_logic::ScriptPresentationEffects::default(),
        )
    }

    pub(crate) fn update_emp_pulse_flights_with_effects(
        &mut self,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        use crate::game_logic::host_emp_pulse::EMP_PULSE_BOMB_TEMPLATE;

        let (tids, payloads) = self.collect_delivery_flight_objects(
            Self::BIT_EMP_FLIGHT,
            |object| matches!(object.cargo_payload(), Some(CargoPayload::EmpPulse { .. })),
            |object| object.effects.payload.emp_pulse_bomb,
        );
        let mut drops: Vec<(Team, Option<u32>, Vec3, ObjectId, u32, u32)> = Vec::new();
        let mut leave = Vec::new();
        let world_min = self.battle.bounds.world_min;
        let world_max = self.battle.bounds.world_max;
        for id in tids {
            let Some(o) = self.objects.get_mut(&id) else {
                continue;
            };
            let pos = o.get_position();
            let Some(delivery) = o.aircraft.flights.cargo_delivery.as_mut() else {
                continue;
            };
            let CargoPayload::EmpPulse { player_id, caster_id } = delivery.payload else {
                continue;
            };
            delivery.flight.fill_missing_bounds(world_min, world_max);
            let target = delivery.flight.target;
            let step = delivery.advance(pos);
            let new_pos = step.position;
            let vel = step.velocity;
            let at_exit = step.off_map;
            let should_drop = step.drop_payload;
            let _ = delivery;
            if should_drop {
                o.kill_delivery_radius_decal();
            }
            let _ = o;
            if !self.set_owned_object_position_with_effects(id, new_pos, self.timing.frame, presentation_effects) {
                continue;
            }
            let Some(o) = self.objects.get_mut(&id) else { continue };
            o.set_velocity_per_tick(vel);
            if vel.length_squared() > 1e-6 {
                o.set_orientation_with_partition_owner(
                    vel.z.p_atan2(vel.x),
                    &mut self.partition_manager,
                );
            }
            if should_drop {
                let team = o.team;
                // C++ ObjectCreationList.cpp:437 creates the payload with the
                // same owner as the transport; its exact controller is that
                // owner residual.
                let owner_player_id = o.owner_player_id;
                let producer = o.work.producer_id.unwrap_or(id);
                drops.push((team, owner_player_id, target, producer, player_id, caster_id));
            }
            if at_exit {
                leave.push(id);
            }
        }
        for id in leave {
            self.mark_object_for_destruction_with_effects(id, None, presentation_effects)?;
        }
        for (team, owner_player_id, target, producer, player_id, caster) in drops {
            let drop_pos = Vec3::new(target.x, 80.0, target.z);
            // C++ ObjectCreationList.cpp:437: `newObject(payloadTmpl, owner)` —
            // the bomb joins the controlling player's default Team, not a
            // faction-label lookup.
            if let Some(bid) = self.create_object_for_owner_or_team_with_effects(
                EMP_PULSE_BOMB_TEMPLATE,
                team,
                owner_player_id,
                drop_pos,
                None,
                presentation_effects,
            ) {
                if let Some(o) = self.objects.get_mut(&bid) {
                    o.work.producer_id = Some(producer);
                    o.release_payload(SpawnedPayloadKind::EmpPulseBomb, target, Vec3::ZERO);
                    let _ = (player_id, caster);
                }
                self.special_ops.deliveries.emp_pulse.record_drop();
            }
        }

        let bombs = payloads.after_release(self);
        let mut destroy = Vec::new();
        for id in bombs {
            let (pos, producer, team) = {
                let Some(o) = self.objects.get_mut(&id) else {
                    continue;
                };
                let mut p = o.get_position();
                p.y += o.velocity_per_tick().y;
                let _ = o;
                if !self.set_owned_object_position_with_effects(id, p, self.timing.frame, presentation_effects) {
                    continue;
                }
                let Some(o) = self.objects.get(&id) else { continue };
                (p, o.work.producer_id, o.team)
            };
            if let Some(impact) = self.struck_ground(pos) {
                let player_id = producer
                    .and_then(|pid| self.objects.get(&pid))
                    .and_then(|o| {
                        self.roster.players
                            .iter()
                            .find(|(_, p)| p.team == o.team)
                            .map(|(id, _)| *id)
                    })
                    .unwrap_or(0);
                let _ = self.apply_emp_pulse_at_with_effects(
                    player_id,
                    impact,
                    producer,
                    presentation_effects,
                );
                self.special_ops.deliveries.emp_pulse.record_detonation();
                let _ = self.dispatch_fx_list_at_host_position_with_effects("WeaponFX_EMPPulseImpact", impact, presentation_effects);
                let _ = self.weapons.combat_particles.spawn(
                    CombatParticleKind::DeathExplosion,
                    pos,
                    self.timing.frame,
                    Some(id),
                    None,
                );
                destroy.push(id);
            }
        }
        for id in destroy {
            self.mark_object_for_destruction_with_effects(id, None, presentation_effects)?;
        }
        self.apply_due_emp_pulse_disables_with_effects(presentation_effects);
        Ok(())
    }

    #[cfg(test)]
    /// C++ SUPERWEAPON_Frenzy OCL Frenzy_InvisibleMarker.
    pub fn spawn_frenzy_invisible_marker(
        &mut self,
        team: Team,
        position: Vec3,
        level: crate::game_logic::host_frenzy::HostFrenzyLevel,
        caster_id: Option<ObjectId>,
    ) -> Option<ObjectId> {
        self.spawn_frenzy_invisible_marker_with_effects(
            team,
            position,
            level,
            caster_id,
            &mut crate::game_logic::ScriptPresentationEffects::default(),
        )
    }

    pub(crate) fn spawn_frenzy_invisible_marker_with_effects(
        &mut self,
        team: Team,
        position: Vec3,
        level: crate::game_logic::host_frenzy::HostFrenzyLevel,
        caster_id: Option<ObjectId>,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> Option<ObjectId> {
        let mid = self.spawn_special_power_marker(
            level.marker_template(),
            team,
            position,
            caster_id,
            presentation_effects,
        )?;
        if let Some(o) = self.objects.get_mut(&mid) {
            o.effects.area_effect.frenzy_invisible_marker = true;
        }
        self.special_ops.tactical_powers.frenzies.record_marker_spawn(mid);
        Some(mid)
    }

    #[cfg(test)]
    pub fn update_frenzy_invisible_markers(&mut self) -> generals_sim::GameLogicResult<()> {
        self.update_frenzy_invisible_markers_with_effects(
            &mut crate::game_logic::ScriptPresentationEffects::default(),
        )
    }

    pub(crate) fn update_frenzy_invisible_markers_with_effects(
        &mut self,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        // Retail DeletionUpdate Min/MaxLifetime = 1ms → 1 frame residual.
        let due = self.special_ops.tactical_powers.frenzies.take_due_marker_deletes();
        for id in due {
            if self
                .objects
                .get(&id)
                .map(|o| o.effects.area_effect.frenzy_invisible_marker)
                .unwrap_or(false)
            {
                // C++ DeletionUpdate: Destroy (NOT kill). Keep body HP and
                // run the owning instance's direct deletion operation.
                self.destroy_object_with_effects(id, presentation_effects)?;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod emp_spark_rng_tests {
    use super::*;

    #[test]
    fn emp_sparks_consume_identical_logic_rng_with_and_without_client_particles() {
        let make_world = || {
            let mut logic = GameLogic::new();
            logic.timing.logic_random.seed_random(0x5EED_1234);
            let mut template = ThingTemplate::new("EmpSparkVictim");
            template.set_health(200.0);
            logic.definitions.templates.insert("EmpSparkVictim".into(), template);
            let id = logic
                .create_object("EmpSparkVictim", Team::China, Vec3::new(10.0, 0.0, 10.0))
                .expect("victim");
            (logic, id)
        };

        let (mut headless_logic, headless_id) = make_world();
        let mut headless_owner = ();
        headless_logic.spawn_emp_sparks_on_victim(headless_id, 150, &mut headless_owner);

        // C++ EMPUpdate.cpp:312 samples GameLogicRandomValue(1,100) after
        // the footprint and height draws. Both worlds must consume that draw.
        let (mut client_logic, client_id) = make_world();
        #[cfg(feature = "game_client")]
        {
            let mut manager = game_client::effects::ParticleSystemManager::new();
            manager.register_template(std::sync::Arc::new(
                game_client::effects::ParticleSystemTemplate::new(
                    crate::game_logic::host_emp_pulse::EMP_SPHEROID_DISABLE_FX.to_string(),
                ),
            ));
            let reference = game_engine::common::random_value::SessionRandom::from_state(
                client_logic.timing.logic_random.snapshot(),
            );
            let geom = *client_logic.objects.get(&client_id).unwrap().geometry_info();
            client_logic.spawn_emp_sparks_on_victim(client_id, 150, &mut manager);
            assert!(
                manager.active_system_count() >= 15,
                "client particle manager should have spawned the EMP spark systems"
            );
            for system in manager.all_particle_systems() {
                let _ = crate::game_logic::host_hero_abilities::disable_fx_footprint_offset(
                    &geom, &reference,
                );
                let _ = reference.next_int(3, geom.max_height_above_position() as i32);
                assert_eq!(system.initial_delay_left(), reference.next_int(1, 100) as u32);
            }
            assert_eq!(client_logic.timing.logic_random.seed_words(), reference.seed_words());
        }
        #[cfg(not(feature = "game_client"))]
        {
            let mut fallback = ();
            client_logic.spawn_emp_sparks_on_victim(client_id, 150, &mut fallback);
        }

        assert_eq!(
            headless_logic.timing.logic_random.seed_words(),
            client_logic.timing.logic_random.seed_words(),
            "EMP spark initial-delay RNG draws must not diverge between headless and client particle runs"
        );
    }

    #[test]
    fn anthrax_gamma_detection_follows_authored_die_modules_not_name() {
        use std::sync::Arc;
        let admitted = |name: &str, body: &str| {
            let mut parser = crate::assets::IniParser::new();
            parser
                .parse_ini_content(&format!("Object {name}\n{body}\nEnd\n"), "anthrax.ini")
                .expect("parse object");
            let mut tmpl = ThingTemplate::new(name);
            tmpl.modules.receiving_object_definition =
                Some(Arc::new(parser.get_definition(name).expect("def").clone()));
            Object::new(tmpl, ObjectId(1), Team::GLA)
        };
        let world = GameLogic::new();

        let decoy = admitted(
            "AnthraxGammaBomb",
            "Behavior = FireWeaponWhenDeadBehavior DieTag\n  DeathWeapon = AnthraxBombWeapon\nEnd",
        );
        assert!(!world.anthrax_bomb_is_gamma(&decoy));

        let by_ocl = admitted(
            "RenamedGammaPayload",
            "Behavior = CreateObjectDie DieTag\n  CreationList = OCL_PoisonFieldAnthraxGammaBomb\nEnd",
        );
        assert!(world.anthrax_bomb_is_gamma(&by_ocl));

        let by_fx = admitted(
            "RenamedGammaFxPayload",
            "Behavior = FXListDie DieTag\n  DeathFX = FX_AnthraxGammaBomb\nEnd",
        );
        assert!(world.anthrax_bomb_is_gamma(&by_fx));

        let bare = Object::new(
            ThingTemplate::new("AnthraxGammaBomb"),
            ObjectId(2),
            Team::GLA,
        );
        assert!(world.anthrax_bomb_is_gamma(&bare));
    }
}
