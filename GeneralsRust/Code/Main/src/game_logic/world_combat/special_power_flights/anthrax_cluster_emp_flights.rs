//! Anthrax, cluster mine and EMP flights plus frenzy markers.

use crate::game_logic::host_deliver_payload::{CargoDelivery, CargoPayload};
use super::*;

impl GameLogic {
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

        let is_payload = |object: &crate::game_logic::Object| object.anthrax_bomb_payload;
        let (tids, existing_payloads) =
            self.collect_delivery_flight_objects(|object| matches!(object.cargo_payload(), Some(CargoPayload::Anthrax(_))), is_payload);
        let has_transports = !tids.is_empty();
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
            let Some(delivery) = o.cargo_delivery.as_mut() else {
                continue;
            };
            let CargoPayload::Anthrax(tier) = delivery.payload else {
                continue;
            };
            delivery.flight.fill_missing_bounds(self.world_min, self.world_max);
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
            if !self.set_owned_object_position_with_effects(id, new_pos, self.frame, presentation_effects) {
                continue;
            }
            let Some(o) = self.objects.get_mut(&id) else { continue };
            o.movement.velocity = vel;
            o.movement.target_position = None;
            if vel.length_squared() > 1e-6 {
                o.set_orientation_with_partition_owner(
                    vel.z.atan2(vel.x),
                    &mut self.partition_manager,
                );
            }
            if should_drop {
                let team = o.team;
                // C++ ObjectCreationList.cpp:437 creates the payload with the
                // same owner as the transport; its exact controller is that
                // owner residual.
                let owner_player_id = o.owner_player_id;
                let producer = o.producer_id.unwrap_or(id);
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
                    o.producer_id = Some(producer);
                    o.anthrax_bomb_payload = true;
                    o.movement.velocity = Vec3::new(plane_vel.x, -14.0, plane_vel.z);
                    let _ = o.set_smart_bomb_target(target);
                }
                self.anthrax_bomb_flight_reg.record_drop();
            }
        }

        let bombs = if has_transports {
            self.objects
                .registered()
                .filter(|(_, object)| is_payload(object) && object.is_alive())
                .map(|(id, _)| *id)
                .collect()
        } else {
            existing_payloads
        };
        let mut destroy = Vec::new();
        for id in bombs {
            let (pos, producer, team) = {
                let Some(o) = self.objects.get_mut(&id) else {
                    continue;
                };
                let mut p = o.get_position();
                p.y += o.movement.velocity.y;
                let _ = o;
                if !self.set_owned_object_position_with_effects(id, p, self.frame, presentation_effects) {
                    continue;
                }
                let Some(o) = self.objects.get(&id) else { continue };
                (p, o.producer_id, o.team)
            };
            if pos.y <= 5.0 {
                let impact = Vec3::new(pos.x, 0.0, pos.z);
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
                let toxin_object = {
                    let bomb_name = self
                        .objects
                        .get(&id)
                        .map(|o| o.template_name.clone())
                        .unwrap_or_default();
                    if bomb_name.to_ascii_lowercase().contains("gamma") {
                        crate::game_logic::special_power_strikes::ANTHRAX_TOXIN_OBJECT_NAME_GAMMA
                    } else {
                        crate::game_logic::special_power_strikes::ANTHRAX_TOXIN_OBJECT_NAME
                    }
                };
                let _ = self.special_power_strikes.spawn_toxin_field_with_params(
                    src,
                    team,
                    impact,
                    self.frame,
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
                self.anthrax_bomb_flight_reg.record_toxin_field();
                let _ = self.combat_particles.spawn(
                    CombatParticleKind::DeathExplosion,
                    pos,
                    self.frame,
                    Some(id),
                    None,
                );
                self.anthrax_bomb_flight_reg.record_detonation();
                destroy.push(id);
            }
        }
        for id in destroy {
            self.mark_object_for_destruction_with_effects(id, None, presentation_effects)?;
        }
        Ok(())
    }

    /// C++ OCL_CreateSneakAttackTunnelStart → GLASneakAttackTunnelNetworkStart residual.
    pub fn spawn_sneak_attack_tunnel_start(
        &mut self,
        mission_id: u32,
        team: Team,
        owner_player_id: Option<u32>,
        position: Vec3,
        placement_angle: f32,
    ) -> Option<ObjectId> {
        self.spawn_sneak_attack_tunnel_start_with_effects(
            mission_id,
            team,
            owner_player_id,
            position,
            placement_angle,
            &mut crate::game_logic::ScriptPresentationEffects::default(),
        )
    }

    pub(crate) fn spawn_sneak_attack_tunnel_start_with_effects(
        &mut self,
        mission_id: u32,
        team: Team,
        owner_player_id: Option<u32>,
        position: Vec3,
        placement_angle: f32,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> Option<ObjectId> {
        use generals_sim::sneak_attack::SNEAK_ATTACK_TUNNEL_START_TEMPLATE;
        use crate::game_logic::{KindOf, ThingTemplate};

        if !self
            .templates
            .contains_key(SNEAK_ATTACK_TUNNEL_START_TEMPLATE)
        {
            let mut t = ThingTemplate::new(SNEAK_ATTACK_TUNNEL_START_TEMPLATE);
            t.add_kind_of(KindOf::Structure)
                .add_kind_of(KindOf::Immobile)
                .set_health(1.0)
                .set_cost(0, 0);
            self.templates
                .insert(SNEAK_ATTACK_TUNNEL_START_TEMPLATE.to_string(), t);
        }
        let sid = self.create_object_for_owner_or_team_with_effects(
            SNEAK_ATTACK_TUNNEL_START_TEMPLATE,
            team,
            owner_player_id,
            position,
            None,
            presentation_effects,
        )?;
        if let Some(o) = self.objects.get_mut(&sid) {
            o.sneak_tunnel_start = true;
            o.set_orientation_with_partition_owner(placement_angle, &mut self.partition_manager);
        }
        self.host_sneak_attacks.record_tunnel_start(mission_id, sid);
        Some(sid)
    }

    /// C++ SUPERWEAPON_ClusterMines ChinaJetCargoPlane + ClusterMinesBomb residual.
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
        if self.receiving_module_content.is_some() {
            // Materialize the receiving definitions before the factory's map skip
            // check; a bare fallback would discard authored gameplay modules.
            if !self.ensure_host_spawn_template(CLUSTER_MINES_OCL_TRANSPORT)
                || !self.ensure_host_spawn_template(CLUSTER_MINES_BOMB_TEMPLATE)
            {
                return None;
            }
        } else {
            if !self.templates.contains_key(CLUSTER_MINES_OCL_TRANSPORT) {
                let mut t = ThingTemplate::new(CLUSTER_MINES_OCL_TRANSPORT);
                t.set_health(600.0)
                    .add_kind_of(KindOf::Aircraft)
                    .add_kind_of(KindOf::Vehicle);
                self.templates
                    .insert(CLUSTER_MINES_OCL_TRANSPORT.to_string(), t);
            }
            if !self.templates.contains_key(CLUSTER_MINES_BOMB_TEMPLATE) {
                let mut t = ThingTemplate::new(CLUSTER_MINES_BOMB_TEMPLATE);
                t.set_health(50.0).add_kind_of(KindOf::Projectile);
                self.templates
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
            o.cargo_delivery = Some(CargoDelivery::start(
                edge, target, self.world_min, self.world_max, CargoPayload::ClusterMines,
            ));
            o.set_orientation_with_partition_owner(dz.atan2(dx), &mut self.partition_manager);
        }
        self.cluster_mines_flight_reg.record_transport();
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

        let is_payload = |object: &crate::game_logic::Object| object.cluster_mines_bomb;
        let (tids, existing_payloads) =
            self.collect_delivery_flight_objects(|object| object.cargo_payload() == Some(CargoPayload::ClusterMines), is_payload);
        let has_transports = !tids.is_empty();
        let mut drops: Vec<(Team, Option<u32>, Vec3, ObjectId, Vec3, Vec3)> = Vec::new();
        let mut leave = Vec::new();
        for id in tids {
            let Some(o) = self.objects.get_mut(&id) else {
                continue;
            };
            let pos = o.get_position();
            let Some(delivery) = o.cargo_delivery.as_mut() else {
                continue;
            };
            if delivery.payload != CargoPayload::ClusterMines {
                continue;
            }
            delivery.flight.fill_missing_bounds(self.world_min, self.world_max);
            let target = delivery.flight.target;
            let step = delivery.advance(pos);
            let _ = delivery;
            if step.drop_payload {
                o.kill_delivery_radius_decal();
            }
            let _ = o;
            if !self.set_owned_object_position_with_effects(id, step.position, self.frame, presentation_effects) {
                continue;
            }
            let Some(o) = self.objects.get_mut(&id) else { continue };
            o.movement.velocity = step.velocity;
            if step.velocity.length_squared() > 1e-6 {
                o.set_orientation_with_partition_owner(
                    step.velocity.z.atan2(step.velocity.x),
                    &mut self.partition_manager,
                );
            }
            if step.drop_payload {
                let team = o.team;
                // C++ ObjectCreationList.cpp:437 creates the payload with the
                // same owner as the transport; its exact controller is that
                // owner residual.
                let owner_player_id = o.owner_player_id;
                let producer = o.producer_id.unwrap_or(id);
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
            let target = apply_cluster_mines_drop_variance(target, &self.logic_random);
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
                    o.producer_id = Some(producer);
                    o.cluster_mines_bomb = true;
                    o.movement.velocity = Vec3::new(plane_vel.x, -14.0, plane_vel.z);
                    let _ = o.set_smart_bomb_target(target);
                }
                self.cluster_mines_flight_reg.record_drop();
            }
        }

        let bombs = if has_transports {
            self.objects
                .registered()
                .filter(|(_, object)| is_payload(object) && object.is_alive())
                .map(|(id, _)| *id)
                .collect()
        } else {
            existing_payloads
        };
        let mut destroy = Vec::new();
        for id in bombs {
            let (pos, team) = {
                let Some(o) = self.objects.get_mut(&id) else {
                    continue;
                };
                let mut p = o.get_position();
                p.y += o.movement.velocity.y;
                let _ = o;
                if !self.set_owned_object_position_with_effects(id, p, self.frame, presentation_effects) {
                    continue;
                }
                let Some(o) = self.objects.get(&id) else { continue };
                (p, o.team)
            };
            if pos.y <= 5.0 {
                let impact = Vec3::new(pos.x, 0.0, pos.z);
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

                self.cluster_mines_flight_reg
                    .record_minefield(mines.len() as u32);
                let _ = self.combat_particles.spawn(
                    CombatParticleKind::DeathExplosion,
                    pos,
                    self.frame,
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

    /// C++ SUPERWEAPON_EMPPulse ChinaJetCargoPlane + EMPPulseBomb residual.
    /// C++ OCL_EMPPulseEffectSpheroids CreateObject EMPPulseEffectSpheroid residual.
    pub fn spawn_emp_pulse_spheroid(
        &mut self,
        position: Vec3,
        producer: ObjectId,
    ) -> Option<ObjectId> {
        self.spawn_emp_pulse_spheroid_with_effects(
            position,
            producer,
            &mut crate::game_logic::ScriptPresentationEffects::default(),
        )
    }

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
        if !self.templates.contains_key(EMP_PULSE_EFFECT_SPHEROID) {
            let mut t = ThingTemplate::new(EMP_PULSE_EFFECT_SPHEROID);
            t.add_kind_of(KindOf::Immobile)
                .set_health(1.0)
                .set_cost(0, 0);
            self.templates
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
            o.emp_pulse_spheroid = true;
            o.producer_id = Some(producer);
            if !o.has_native_emp_update() {
                fallback_expiry = Some(self.frame.saturating_add(EMP_SPHEROID_LIFETIME_FRAMES));
                o.emp_pulse_spheroid_expires_frame = fallback_expiry;
            }
            o.visual_draw_state_revision = o.visual_draw_state_revision.wrapping_add(1);
        }
        self.note_emp_spheroid_expiry(fallback_expiry);
        self.emp_pulses.record_spheroid_spawn();
        self.emp_pulse_flight_reg.record_spheroid();
        Some(sid)
    }

    /// C++ ProjectileDetonationOCL CreateObject EMPPatriotEffectSpheroid.
    /// Shares EMPUpdate Lifetime expire with EMPPulseEffectSpheroid.
    pub fn spawn_emp_patriot_spheroid(
        &mut self,
        position: Vec3,
        producer: ObjectId,
    ) -> Option<ObjectId> {
        self.spawn_emp_patriot_spheroid_with_effects(
            position,
            producer,
            &mut crate::game_logic::ScriptPresentationEffects::default(),
        )
    }

    pub(crate) fn spawn_emp_patriot_spheroid_with_effects(
        &mut self,
        position: Vec3,
        producer: ObjectId,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> Option<ObjectId> {
        use crate::game_logic::host_base_defense::EMP_PATRIOT_EFFECT_SPHEROID;
        use crate::game_logic::host_emp_pulse::EMP_SPHEROID_LIFETIME_FRAMES;
        use crate::game_logic::{KindOf, ThingTemplate};

        // C++ ObjectCreationList.cpp:1302-1305 (GenericObjectCreationNugget::
        // reallyCreate): the ProjectileDetonationOCL CreateObject nugget owns
        // the spheroid through the source object's EXACT controlling player
        // (`getControllingPlayer()->getDefaultTeam()`), never a faction-label
        // lookup (ambiguous with two same-faction players). A missing source
        // object creates nothing, matching the landed deliver-payload
        // siblings, and a dangling controller fails closed. An ownerless
        // source keeps the legacy team-only fallback.
        let (team, source_owner_player_id) = {
            let source = self.objects.get(&producer)?;
            let owner_player_id = if source.owner_player_id.is_some() {
                Some(self.player_owner_for_host_object(source)?)
            } else {
                None
            };
            (source.team, owner_player_id)
        };
        if !self.templates.contains_key(EMP_PATRIOT_EFFECT_SPHEROID) {
            let mut t = ThingTemplate::new(EMP_PATRIOT_EFFECT_SPHEROID);
            t.add_kind_of(KindOf::Immobile)
                .set_health(1.0)
                .set_cost(0, 0);
            self.templates
                .insert(EMP_PATRIOT_EFFECT_SPHEROID.to_string(), t);
        }
        // C++ ObjectCreationList.cpp:1345: `newObject(tmpl, debrisOwner)` —
        // the spheroid joins the controlling player's default Team.
        let sid = self.create_object_for_owner_or_team_with_effects(
            EMP_PATRIOT_EFFECT_SPHEROID,
            team,
            source_owner_player_id,
            position,
            None,
            presentation_effects,
        )?;
        let mut fallback_expiry = None;
        if let Some(o) = self.objects.get_mut(&sid) {
            o.emp_pulse_spheroid = true;
            o.producer_id = Some(producer);
            if !o.has_native_emp_update() {
                fallback_expiry = Some(self.frame.saturating_add(EMP_SPHEROID_LIFETIME_FRAMES));
                o.emp_pulse_spheroid_expires_frame = fallback_expiry;
            }
            o.visual_draw_state_revision = o.visual_draw_state_revision.wrapping_add(1);
        }
        self.note_emp_spheroid_expiry(fallback_expiry);
        self.supw_patriot_emp_spheroids_spawned =
            self.supw_patriot_emp_spheroids_spawned.saturating_add(1);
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
            leftover_emp_spark_dome_clamp, leftover_emp_spark_initial_delay,
            leftover_emp_spark_lifetime, leftover_emp_spark_z,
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
        let lifetime = leftover_emp_spark_lifetime(disabled_duration_frames);
        let frame = self.frame;
        let is_shrouded = self.host_fx_object_is_shrouded(victim_id.0);
        for _ in 0..count {
            let mut offset =
                crate::game_logic::host_hero_abilities::leftover_disable_fx_footprint_offset(
                    &geom,
                    &self.logic_random,
                );
            offset.y = leftover_emp_spark_z(height, &self.logic_random);
            offset = leftover_emp_spark_dome_clamp(offset, height);
            // C++ EMPUpdate.cpp:294-312: draw initial delay from the logic RNG
            // unconditionally for every spark so headless/shrouded runs advance
            // the logic seed identically to full client builds.
            let initial_delay = leftover_emp_spark_initial_delay(&self.logic_random);
            let Some(pid) = self
                .combat_particles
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
            if let Some(client_id) = self
                .combat_particles
                .get(pid)
                .and_then(|e| e.client_system_id)
            {
                if let Some(manager) = particle_owner.particle_systems_mut() {
                    if let Some(system) = manager.find_particle_system_mut(client_id) {
                        system.set_initial_delay(initial_delay);
                    }
                }
            }
            #[cfg(not(feature = "game_client"))]
            let _ = initial_delay;
            self.hero_abilities
                .record_leftover_disable_fx_until(pid, frame.saturating_add(lifetime));
            self.supw_patriot_emp_sparks_spawned =
                self.supw_patriot_emp_sparks_spawned.saturating_add(1);
        }
    }

    pub(crate) fn note_emp_spheroid_expiry(&mut self, deadline: Option<u32>) {
        if let Some(deadline) = deadline {
            self.emp_pulses.note_fallback_expiry(deadline);
        }
    }

    pub fn update_emp_pulse_spheroids(&mut self) -> generals_sim::GameLogicResult<()> {
        self.update_emp_pulse_spheroids_with_effects(
            &mut crate::game_logic::ScriptPresentationEffects::default(),
        )
    }

    pub(crate) fn update_emp_pulse_spheroids_with_effects(
        &mut self,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        let frame = self.frame;
        self.apply_due_emp_pulse_disables_with_effects(presentation_effects);

        if !self.emp_pulses.take_due_fallback_expiry(frame) {
            return Ok(());
        }
        // Keep the roster order on expiry frames. Deleted or replaced
        // spheroids can leave an early deadline but never an expired object.
        let mut next_expiry = None::<u32>;
        let due: Vec<ObjectId> = self
            .objects
            .registered()
            .filter_map(|(id, object)| {
                if !object.emp_pulse_spheroid {
                    return None;
                }
                let expiry = object.emp_pulse_spheroid_expires_frame?;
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
                // Wave 752: under damage authority, do not zero host HP mid-frame
                // (dual with GW HP writeback). Project lethal via damage log + flags.
                {
                    o.internal_change_health(-o.health.current);
                }
                o.status.destroyed = true;
                o.status.effectively_dead = true;
                o.emp_pulse_spheroid = false;
            }
            self.emp_pulses.remove_spheroid(id);
            if let Err(error) = self.mark_object_for_destruction_with_effects(id, None, presentation_effects) {
                self.note_emp_spheroid_expiry(Some(frame));
                return Err(error);
            }
        }
        Ok(())
    }

    pub fn spawn_emp_pulse_flight(
        &mut self,
        source_id: ObjectId,
        target: Vec3,
        player_id: u32,
    ) -> Option<ObjectId> {
        self.spawn_emp_pulse_flight_with_effects(
            source_id,
            target,
            player_id,
            &mut crate::game_logic::ScriptPresentationEffects::default(),
        )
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
        if !self.templates.contains_key(EMP_PULSE_OCL_TRANSPORT) {
            let mut t = ThingTemplate::new(EMP_PULSE_OCL_TRANSPORT);
            t.set_health(600.0)
                .add_kind_of(KindOf::Aircraft)
                .add_kind_of(KindOf::Vehicle);
            self.templates
                .insert(EMP_PULSE_OCL_TRANSPORT.to_string(), t);
        }
        if !self.templates.contains_key(EMP_PULSE_BOMB_TEMPLATE) {
            let mut t = ThingTemplate::new(EMP_PULSE_BOMB_TEMPLATE);
            t.set_health(50.0).add_kind_of(KindOf::Projectile);
            self.templates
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
            o.cargo_delivery = Some(CargoDelivery::start(
                edge, target, self.world_min, self.world_max, CargoPayload::EmpPulse { player_id, caster_id: source_id.0 },
            ));
            o.set_orientation_with_partition_owner(dz.atan2(dx), &mut self.partition_manager);
        }
        self.emp_pulse_flight_reg.record_transport();
        let _ = self.create_delivery_radius_decal_with_effects(
            tid,
            target,
            crate::game_logic::host_emp_pulse::EMP_PULSE_DELIVERY_DECAL_RADIUS,
            presentation_effects,
        );
        Some(tid)
    }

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

        let is_payload = |object: &crate::game_logic::Object| object.emp_pulse_bomb;
        let (tids, existing_payloads) =
            self.collect_delivery_flight_objects(|object| matches!(object.cargo_payload(), Some(CargoPayload::EmpPulse { .. })), is_payload);
        let has_transports = !tids.is_empty();
        let mut drops: Vec<(Team, Option<u32>, Vec3, ObjectId, u32, u32)> = Vec::new();
        let mut leave = Vec::new();
        let world_min = self.world_min;
        let world_max = self.world_max;
        for id in tids {
            let Some(o) = self.objects.get_mut(&id) else {
                continue;
            };
            let pos = o.get_position();
            let Some(delivery) = o.cargo_delivery.as_mut() else {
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
            if !self.set_owned_object_position_with_effects(id, new_pos, self.frame, presentation_effects) {
                continue;
            }
            let Some(o) = self.objects.get_mut(&id) else { continue };
            o.movement.velocity = vel;
            if vel.length_squared() > 1e-6 {
                o.set_orientation_with_partition_owner(
                    vel.z.atan2(vel.x),
                    &mut self.partition_manager,
                );
            }
            if should_drop {
                let team = o.team;
                // C++ ObjectCreationList.cpp:437 creates the payload with the
                // same owner as the transport; its exact controller is that
                // owner residual.
                let owner_player_id = o.owner_player_id;
                let producer = o.producer_id.unwrap_or(id);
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
                    o.producer_id = Some(producer);
                    o.emp_pulse_bomb = true;
                    o.movement.velocity = Vec3::new(0.0, -14.0, 0.0);
                    let _ = o.set_smart_bomb_target(target);
                    let _ = (player_id, caster);
                }
                self.emp_pulse_flight_reg.record_drop();
            }
        }

        let bombs = if has_transports {
            self.objects
                .registered()
                .filter(|(_, object)| is_payload(object) && object.is_alive())
                .map(|(id, _)| *id)
                .collect()
        } else {
            existing_payloads
        };
        let mut destroy = Vec::new();
        for id in bombs {
            let (pos, producer, team) = {
                let Some(o) = self.objects.get_mut(&id) else {
                    continue;
                };
                let mut p = o.get_position();
                p.y += o.movement.velocity.y;
                let _ = o;
                if !self.set_owned_object_position_with_effects(id, p, self.frame, presentation_effects) {
                    continue;
                }
                let Some(o) = self.objects.get(&id) else { continue };
                (p, o.producer_id, o.team)
            };
            if pos.y <= 5.0 {
                let impact = Vec3::new(pos.x, 0.0, pos.z);
                let player_id = producer
                    .and_then(|pid| self.objects.get(&pid))
                    .and_then(|o| {
                        self.players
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
                self.emp_pulse_flight_reg.record_detonation();
                let _ = self.combat_particles.spawn(
                    CombatParticleKind::DeathExplosion,
                    pos,
                    self.frame,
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

    /// C++ SUPERWEAPON_Frenzy OCL Frenzy_InvisibleMarker residual.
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
        use crate::game_logic::{KindOf, ThingTemplate};

        // C++ ObjectCreationList.cpp:1302-1305 (GenericObjectCreationNugget::
        // reallyCreate): SUPERWEAPON_Frenzy* is a CreateObject nugget fired
        // by OCLSpecialPower with the invoker as primary
        // (OCLSpecialPower.cpp:163-185), so the marker owner is the invoker's
        // EXACT controlling player (`getControllingPlayer()->getDefaultTeam()`),
        // never a faction-label lookup (ambiguous with two same-faction
        // players). A present-but-missing invoker object creates nothing and
        // a dangling controller fails closed, matching the landed
        // deliver-payload siblings. No invoker object at all (script/test
        // convenience paths with no C++ analog) or an ownerless invoker keeps
        // the legacy team-only fallback byte-identical.
        let source_owner_player_id = match caster_id {
            Some(cid) => {
                let source = self.objects.get(&cid)?;
                if source.owner_player_id.is_some() {
                    Some(self.player_owner_for_host_object(source)?)
                } else {
                    None
                }
            }
            None => None,
        };
        let tmpl = level.marker_template();
        if !self.templates.contains_key(tmpl) {
            let mut t = ThingTemplate::new(tmpl);
            t.add_kind_of(KindOf::Immobile)
                .set_health(1.0)
                .set_cost(0, 0);
            self.templates.insert(tmpl.to_string(), t);
        }
        // C++ ObjectCreationList.cpp:1345: `newObject(tmpl, debrisOwner)` —
        // the marker joins the controlling player's default Team.
        let mid = self.create_object_for_owner_or_team_with_effects(
            tmpl,
            team,
            source_owner_player_id,
            position,
            None,
            presentation_effects,
        )?;
        if let Some(o) = self.objects.get_mut(&mid) {
            o.frenzy_invisible_marker = true;
        }
        self.frenzies.record_marker_spawn(mid);
        Some(mid)
    }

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
        let due = self.frenzies.take_due_marker_deletes();
        for id in due {
            if self
                .objects
                .get(&id)
                .map(|o| o.frenzy_invisible_marker)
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
            logic.logic_random.seed_random(0x5EED_1234);
            let mut template = ThingTemplate::new("EmpSparkVictim");
            template.set_health(200.0);
            logic.templates.insert("EmpSparkVictim".into(), template);
            let id = logic
                .create_object("EmpSparkVictim", Team::China, Vec3::new(10.0, 0.0, 10.0))
                .expect("victim");
            (logic, id)
        };

        let (mut headless_logic, headless_id) = make_world();
        let mut headless_owner = ();
        headless_logic.spawn_emp_sparks_on_victim(headless_id, 150, &mut headless_owner);

        // Reference: manually run the exact same RNG draws expected per spark
        // (footprint + z + initial_delay for 15 sparks on default geometry).
        let (mut client_logic, client_id) = make_world();
        #[cfg(feature = "game_client")]
        {
            let mut manager = game_client::effects::ParticleSystemManager::new();
            manager.register_template(std::sync::Arc::new(
                game_client::effects::ParticleSystemTemplate::new(
                    crate::game_logic::host_emp_pulse::EMP_SPHEROID_DISABLE_FX.to_string(),
                ),
            ));
            client_logic.spawn_emp_sparks_on_victim(client_id, 150, &mut manager);
            assert!(
                manager.active_system_count() >= 15,
                "client particle manager should have spawned the EMP spark systems"
            );
        }
        #[cfg(not(feature = "game_client"))]
        {
            let mut fallback = ();
            client_logic.spawn_emp_sparks_on_victim(client_id, 150, &mut fallback);
        }

        assert_eq!(
            headless_logic.logic_random.seed_words(),
            client_logic.logic_random.seed_words(),
            "EMP spark initial-delay RNG draws must not diverge between headless and client particle runs"
        );
    }
}
