//! Leaflet, paradrop, daisy cutter and anthrax bomb flights.

use generals_game_domain::math::PortableMath as _;
use crate::game_logic::host_deliver_payload::{CargoDelivery, CargoPayload};
use super::*;

fn object_authors_death_token(def: &crate::assets::ObjectDefinition, token: &str) -> bool {
    def.behavior_modules.iter().any(|m| {
        (m.class_name.eq_ignore_ascii_case("FireWeaponWhenDeadBehavior")
            && m.attribute("DeathWeapon")
                .is_some_and(|v| v.to_ascii_lowercase().contains(token)))
            || (m.class_name.eq_ignore_ascii_case("CreateObjectDie")
                && m.attribute("CreationList")
                    .is_some_and(|v| v.to_ascii_lowercase().contains(token)))
            || (m.class_name.eq_ignore_ascii_case("FXListDie")
                && m.attribute("DeathFX")
                    .is_some_and(|v| v.to_ascii_lowercase().contains(token)))
    })
}

fn object_has_any_die_payload_module(def: &crate::assets::ObjectDefinition) -> bool {
    def.behavior_modules.iter().any(|m| {
        m.class_name.eq_ignore_ascii_case("FireWeaponWhenDeadBehavior")
            || m.class_name.eq_ignore_ascii_case("CreateObjectDie")
            || m.class_name.eq_ignore_ascii_case("FXListDie")
    })
}

impl GameLogic {
    /// C++ SUPERWEAPON_LeafletDrop AmericaJetB52 + LeafletContainer.
    pub(crate) fn spawn_leaflet_b52_flight_with_effects(
        &mut self,
        source_id: ObjectId,
        target: Vec3,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> Option<ObjectId> {
        use crate::game_logic::host_leaflet_drop::{
            LEAFLET_CONTAINER_OBJECT, LEAFLET_DECAL_RADIUS, LEAFLET_TRANSPORT,
        };
        use crate::game_logic::{KindOf, ThingTemplate};

        // C++ ObjectCreationList.cpp:264 (DeliverPayloadNugget::create):
        // `owner = primaryObj->getControllingPlayer()->getDefaultTeam()` —
        // the invoker's EXACT controlling player, never a faction-label
        // lookup (which is ambiguous with two same-faction players). As in
        // C++ lines 258-262 a missing primary creates nothing, and a dangling
        // controller fails closed like the paradrop sibling below. An
        // ownerless source keeps the legacy team-only fallback: retail
        // invokers always have a controlling player, which C++ dereferences
        // unconditionally.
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
        if !self.definitions.templates.contains_key(LEAFLET_TRANSPORT) {
            let mut t = ThingTemplate::new(LEAFLET_TRANSPORT);
            t.set_health(500.0)
                .add_kind_of(KindOf::Aircraft)
                .add_kind_of(KindOf::Vehicle);
            self.definitions.templates.insert(LEAFLET_TRANSPORT.to_string(), t);
        }
        // Ensure container template for drop.
        if !self.definitions.templates.contains_key(LEAFLET_CONTAINER_OBJECT) {
            let mut t = ThingTemplate::new(LEAFLET_CONTAINER_OBJECT);
            t.set_health(100.0).add_kind_of(KindOf::Projectile);
            self.definitions.templates
                .insert(LEAFLET_CONTAINER_OBJECT.to_string(), t);
        }
        // C++ ObjectCreationList.cpp:360: the transport is created on the
        // invoker's controlling player's default Team (`newObject(ttn, owner)`).
        let tid = self.create_object_for_owner_or_team_with_effects(
            LEAFLET_TRANSPORT,
            team,
            source_owner_player_id,
            edge,
            None,
            presentation_effects,
        )?;
        if let Some(o) = self.objects.get_mut(&tid) {
            o.note_producer(source_id);
            o.effects.payload.leaflet_transport_target = Some(target);
            o.set_orientation_with_partition_owner(dz.p_atan2(dx), &mut self.partition_manager);
        }
        self.special_ops.deployments.host_leaflet_drops.transports_spawned =
            self.special_ops.deployments.host_leaflet_drops.transports_spawned.saturating_add(1);
        let _ = self.create_delivery_radius_decal_with_effects(
            tid,
            target,
            LEAFLET_DECAL_RADIUS,
            presentation_effects,
        );
        Some(tid)
    }

    pub fn update_leaflet_b52_flights(&mut self) {
        self.update_leaflet_b52_flights_with_effects(
            &mut crate::game_logic::ScriptPresentationEffects::default(),
        )
    }

    pub(crate) fn update_leaflet_b52_flights_with_effects(
        &mut self,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) {
        use crate::game_logic::host_deliver_payload::{
            head_off_map_exit_point_residual, is_off_map_residual,
        };
        use crate::game_logic::host_leaflet_drop::{
            LEAFLET_CONTAINER_OBJECT, LEAFLET_DELIVERY_DISTANCE,
        };

        let (tids, payloads) = self.collect_delivery_flight_objects(
            Self::BIT_LEAFLET_FLIGHT,
            |object| object.effects.payload.leaflet_transport_target.is_some(),
            |object| object.effects.payload.leaflet_container,
        );
        let mut drops: Vec<(ObjectId, Team, Option<u32>, Vec3, ObjectId)> = Vec::new();
        let mut leave = Vec::new();
        for id in tids {
            let Some(o) = self.objects.get_mut(&id) else {
                continue;
            };
            let Some(target) = o.effects.payload.leaflet_transport_target else {
                continue;
            };
            let pos = o.get_position();
            let dest_off_map = is_off_map_residual(
                target,
                self.battle.bounds.world_min.x,
                self.battle.bounds.world_min.z,
                self.battle.bounds.world_max.x,
                self.battle.bounds.world_max.z,
            );
            let dx = target.x - pos.x;
            let dz = target.z - pos.z;
            let dist = (dx * dx + dz * dz).sqrt();
            let speed = 20.0_f32;
            let mut new_pos = pos;
            new_pos.y = new_pos.y.max(140.0);
            if dist > 1.0 {
                let step = speed.min(dist);
                new_pos.x += dx / dist * step;
                new_pos.z += dz / dist * step;
                let _ = o;
                if !self.set_owned_object_position_with_effects(id, new_pos, self.timing.frame, presentation_effects) {
                    continue;
                }
                let Some(o) = self.objects.get_mut(&id) else { continue };
                o.set_velocity_per_tick(new_pos - pos);
                o.set_orientation_with_partition_owner(dz.p_atan2(dx), &mut self.partition_manager);
            }
            let Some(o) = self.objects.get_mut(&id) else { continue };
            // C++ DeliverPayloadAIUpdate.cpp:354-365 releases within the full
            // DeliveryDistance (retail SUPERWEAPON_LeafletDrop = 160), expanded
            // by PreOpenDistance only while inbound. Retail LeafletDrop sets no
            // PreOpenDistance (→ 0 residual), so the band is the full delivery
            // distance with no 0.5 factor.
            if !dest_off_map && dist <= LEAFLET_DELIVERY_DISTANCE {
                let team = o.team;
                // C++ ObjectCreationList.cpp:437/453 creates the payload and
                // its container with the same owner as the transport at spawn;
                // the transport's exact controller is that owner residual.
                let owner_player_id = o.owner_player_id;
                let producer = o.work.producer_id.unwrap_or(id);
                let exit = head_off_map_exit_point_residual(
                    new_pos,
                    dx,
                    dz,
                    self.battle.bounds.world_min.x,
                    self.battle.bounds.world_min.z,
                    self.battle.bounds.world_max.x,
                    self.battle.bounds.world_max.z,
                );
                o.effects.payload.leaflet_transport_target = Some(exit);
                o.kill_delivery_radius_decal();
                drops.push((id, team, owner_player_id, target, producer));
            }
            if dest_off_map
                && is_off_map_residual(
                    new_pos,
                    self.battle.bounds.world_min.x,
                    self.battle.bounds.world_min.z,
                    self.battle.bounds.world_max.x,
                    self.battle.bounds.world_max.z,
                )
            {
                leave.push(id);
            }
        }
        for id in leave {
            let _ = self.mark_object_for_destruction_with_effects(id, None, presentation_effects);
        }
        for (_tid, team, owner_player_id, target, producer) in drops {
            let drop_pos = Vec3::new(target.x, 80.0, target.z);
            // C++ ObjectCreationList.cpp:453: `newObject(putInContainerTmpl, owner)`
            // — the container joins the controlling player's default Team, not a
            // faction-label lookup.
            if let Some(cid) = self.create_object_for_owner_or_team_with_effects(
                LEAFLET_CONTAINER_OBJECT,
                team,
                owner_player_id,
                drop_pos,
                None,
                presentation_effects,
            ) {
                if let Some(o) = self.objects.get_mut(&cid) {
                    o.work.producer_id = Some(producer);
                    o.release_payload(SpawnedPayloadKind::LeafletContainer, target, Vec3::ZERO);
                }
                self.special_ops.deployments.host_leaflet_drops.containers_dropped =
                    self.special_ops.deployments.host_leaflet_drops.containers_dropped.saturating_add(1);
            }
        }

        // C++ LeafletDropBehavior::update first tick: create + attachToObject.
        let containers = payloads.after_release(self);
        for id in containers {
            let Some(o) = self.objects.get_mut(&id) else {
                continue;
            };
            let first_fx = self
                .special_ops
                .deployments
                .host_leaflet_drops
                .try_mark_leaflet_fx_started(id.0);
            if first_fx
                && let Some(fx_name) =
                    crate::game_logic::host_leaflet_drop::leaflet_fx_particle_name(
                        &o.thing().template,
                    )
            {
                let p = o.get_position();
                let _ = self.weapons.combat_particles.spawn_named(
                    CombatParticleKind::ParticleSysBone,
                    fx_name,
                    p,
                    self.timing.frame,
                    Some(id),
                    None,
                    presentation_effects,
                );
            }
            let mut p = o.get_position();
            p.y += o.velocity_per_tick().y;
            let _ = o;
            if !self.set_owned_object_position_with_effects(id, p, self.timing.frame, presentation_effects) {
                continue;
            }
            // Retail LeafletContainer HeightDieUpdate ModuleTag_08:
            // TargetHeight 5 above terrain, TargetHeightIncludesStructures No.
            // HeightDieUpdate.cpp:191-216 calls Object::kill below that height;
            // LeafletDropBehavior::onDie (not a timed cloud) then pulses once.
            let terrain_y = self.terrain_ground_height_at(p).unwrap_or(0.0);
            if p.y < terrain_y + 5.0 {
                // Even without SnapToGroundOnDeath, HeightDieUpdate clamps a
                // below-terrain corpse position back to the terrain plane.
                if p.y < terrain_y {
                    p.y = terrain_y;
                    if !self.set_owned_object_position_with_effects(id, p, self.timing.frame, presentation_effects) {
                        continue;
                    }
                }
                let _ = self.apply_owned_kill_with_effects(
                    id,
                    crate::game_logic::combat::DamageType::Unresistable,
                    crate::game_logic::host_usa_pilot::HostDeathType::Normal,
                    presentation_effects,
                );
            }
        }
    }

    /// C++ SUPERWEAPON_Paradrop AmericaJetCargoPlane.
    pub fn spawn_paradrop_cargo_plane(
        &mut self,
        source_id: ObjectId,
        target: Vec3,
    ) -> Option<ObjectId> {
        self.spawn_paradrop_cargo_plane_with_effects(
            source_id,
            target,
            false,
            &mut crate::game_logic::ScriptPresentationEffects::default(),
        )
    }

    pub(crate) fn spawn_paradrop_cargo_plane_with_effects(
        &mut self,
        source_id: ObjectId,
        target: Vec3,
        authored_delivery: bool,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> Option<ObjectId> {
        use crate::game_logic::host_paradrop::{
            PARADROP_DECAL_RADIUS, PARADROP_OCL, PARADROP_TRANSPORT,
        };
        use generals_sim::object_creation_list::ObjectCreationNugget;

        let start_at_preferred_height = authored_delivery
            && self.object_creation_list_definition(PARADROP_OCL).is_some_and(|list| {
                matches!(
                    list.nuggets(),
                    [ObjectCreationNugget::DeliverPayload(delivery)]
                        if delivery.transport_name.eq_ignore_ascii_case(PARADROP_TRANSPORT)
                            && delivery.start_at_preferred_height
                )
            });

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
        edge.y = 160.0;
        let dx = target.x - edge.x;
        let dz = target.z - edge.z;
        let tid = self.create_object_for_owner_or_team_with_effects(
            PARADROP_TRANSPORT,
            team,
            source_owner_player_id,
            edge,
            None,
            presentation_effects,
        )?;
        if let Some(o) = self.objects.get_mut(&tid) {
            o.note_producer(source_id);
            o.status.airborne_target = true;
            o.effects.payload.paradrop_transport_target = Some(target);
            o.set_orientation_with_partition_owner(dz.p_atan2(dx), &mut self.partition_manager);
        }
        if start_at_preferred_height
            && let Some(plane) = self.objects.get(&tid)
            && let Some(locomotor) = plane
                .motion
                .locomotor
                .selected_locomotor_definition
                .as_deref()
        {
            // DeliverPayloadNugget::create moves the transport to its
            // selected locomotor's preferred height above the launch ground.
            let birth = (plane.display.visual_object_generation, self.view.visual_world_epoch);
            edge.y = self.raw_terrain_ground_height_at(edge) + locomotor.preferred_height;
            if !self.set_owned_object_position_with_effects(tid, edge, self.timing.frame, presentation_effects)
                || !self.spawn_identity_matches(tid, birth.0, birth.1)
            {
                return None;
            }
        }
        self.special_ops.deployments.host_paradrops.transports_spawned =
            self.special_ops.deployments.host_paradrops.transports_spawned.saturating_add(1);
        let _ = self.create_delivery_radius_decal_with_effects(
            tid,
            target,
            PARADROP_DECAL_RADIUS,
            presentation_effects,
        );
        Some(tid)
    }

    pub fn update_paradrop_cargo_planes(&mut self) {
        self.update_paradrop_cargo_planes_with_effects(
            &mut crate::game_logic::ScriptPresentationEffects::default(),
        )
    }

    pub(in crate::game_logic) fn authored_paradrop_owns_motion(
        &self,
        id: ObjectId,
        object: &crate::game_logic::Object,
    ) -> bool {
        object.effects.payload.paradrop_transport_target.is_some()
            && object.is_alive()
            && self.special_ops.deployments.host_paradrops.owns_transport(id)
    }

    pub(crate) fn update_paradrop_cargo_planes_with_effects(
        &mut self,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) {
        use crate::game_logic::host_deliver_payload::{
            B52_SPEED_PER_FRAME, head_off_map_exit_point_residual, is_off_map_residual,
        };
        use crate::game_logic::host_paradrop::{
            HostParadropPhase, PARADROP_DELIVERY_DISTANCE, PARADROP_PARACHUTE_CONTAINER,
            PARADROP_PRE_OPEN_DISTANCE,
        };

        use crate::game_logic::host_enum_table_residual::{
            door_1_closing_model_bit, door_1_opening_model_bit,
        };
        let closing = 1_u128 << door_1_closing_model_bit();
        let opening = 1_u128 << door_1_opening_model_bit();
        let mut authored = std::collections::BTreeMap::new();
        for (mission, id, phase, target) in self.special_ops.deployments.host_paradrops.authored_transports() {
            let Some(plane) = self.objects.get_mut(&id).filter(|plane| plane.is_alive()) else {
                self.special_ops.deployments.host_paradrops.finish_transport(mission);
                continue;
            };
            if matches!(phase, HostParadropPhase::Completed | HostParadropPhase::Cancelled) {
                if plane.effects.payload.paradrop_transport_target.is_none_or(|dest| dest == target) {
                    let yaw = plane.get_orientation();
                    plane.effects.payload.paradrop_transport_target = Some(head_off_map_exit_point_residual(
                        plane.get_position(), yaw.p_cos(), yaw.p_sin(),
                        self.battle.bounds.world_min.x, self.battle.bounds.world_min.z, self.battle.bounds.world_max.x, self.battle.bounds.world_max.z,
                    ));
                    plane.kill_delivery_radius_decal();
                    plane.model_condition_bits = (plane.model_condition_bits & !opening) | closing;
                }
            } else {
                // A restored plane can recover its ingress target directly from its mission.
                plane.effects.payload.paradrop_transport_target = Some(target);
            }
            authored.insert(id, (mission, phase));
        }

        let (tids, payloads) = self.collect_delivery_flight_objects(
            Self::BIT_PARADROP_FLIGHT,
            |object| object.effects.payload.paradrop_transport_target.is_some(),
            |object| object.effects.payload.paradrop_parachute,
        );
        let mut drops = Vec::new();
        let mut leave = Vec::new();
        for id in tids {
            let Some(o) = self.objects.get_mut(&id) else {
                continue;
            };
            let Some(target) = o.effects.payload.paradrop_transport_target else {
                continue;
            };
            let owns_delivery = authored.get(&id).copied();
            let pos = o.get_position();
            let dest_off_map = is_off_map_residual(
                target,
                self.battle.bounds.world_min.x,
                self.battle.bounds.world_min.z,
                self.battle.bounds.world_max.x,
                self.battle.bounds.world_max.z,
            );
            let dx = target.x - pos.x;
            let dz = target.z - pos.z;
            let dist = (dx * dx + dz * dz).sqrt();
            let speed = if owns_delivery.is_some() {
                B52_SPEED_PER_FRAME
            } else {
                18.0
            };
            let delivering = matches!(owns_delivery, Some((_, HostParadropPhase::Dropping)));
            let mut new_pos = pos;
            if owns_delivery.is_none() {
                new_pos.y = new_pos.y.max(150.0);
            }
            if delivering {
                // C++ DeliveringState leaves the ApproachState flight command active.
                // Keep flying through the drop zone while the doors open and each chute exits.
                let heading = o.get_orientation();
                new_pos.x += heading.p_cos() * speed;
                new_pos.z += heading.p_sin() * speed;
            } else if dist > 1.0 || (dist > 0.0 && owns_delivery.is_some()) {
                let step = speed.min(dist);
                new_pos.x += dx / dist * step;
                new_pos.z += dz / dist * step;
            }
            if new_pos.x != pos.x || new_pos.z != pos.z {
                let _ = o;
                if !self.set_owned_object_position_with_effects(id, new_pos, self.timing.frame, presentation_effects) {
                    continue;
                }
                let Some(o) = self.objects.get_mut(&id) else { continue };
                o.set_velocity_per_tick(new_pos - pos);
                if !delivering {
                    o.set_orientation_with_partition_owner(dz.p_atan2(dx), &mut self.partition_manager);
                }
            }
            let Some(o) = self.objects.get_mut(&id) else { continue };
            if let Some((mission, phase)) = owns_delivery {
                let remaining = glam::Vec2::new(target.x - new_pos.x, target.z - new_pos.z);
                let inbound = remaining.length_squared() < dist * dist;
                // DeliverPayloadAIUpdate uses PreOpenDistance only while closing
                // on the target. A plane already at its destination can deliver.
                if phase == HostParadropPhase::Approaching
                    && !dest_off_map
                    && (dist == 0.0
                        || (inbound && remaining.length_squared() < PARADROP_PRE_OPEN_DISTANCE.powi(2)))
                {
                    o.model_condition_bits = (o.model_condition_bits & !closing) | opening;
                    self.special_ops.deployments.host_paradrops.begin_tier_one_delivery(mission, self.timing.frame);
                }
            } else if !dest_off_map && dist <= PARADROP_DELIVERY_DISTANCE {
                let team = o.team;
                let owner_player_id = o.owner_player_id;
                let producer = o.work.producer_id.unwrap_or(id);
                let exit = head_off_map_exit_point_residual(
                    new_pos,
                    dx,
                    dz,
                    self.battle.bounds.world_min.x,
                    self.battle.bounds.world_min.z,
                    self.battle.bounds.world_max.x,
                    self.battle.bounds.world_max.z,
                );
                o.effects.payload.paradrop_transport_target = Some(exit);
                o.kill_delivery_radius_decal();
                drops.push((team, owner_player_id, target, producer));
            }
            if dest_off_map
                && is_off_map_residual(
                    new_pos,
                    self.battle.bounds.world_min.x,
                    self.battle.bounds.world_min.z,
                    self.battle.bounds.world_max.x,
                    self.battle.bounds.world_max.z,
                )
            {
                leave.push(id);
            }
        }
        for id in leave {
            if let Some(&(mission, _)) = authored.get(&id) {
                self.special_ops.deployments.host_paradrops.finish_transport(mission);
            }
            let _ = self.mark_object_for_destruction_with_effects(id, None, presentation_effects);
        }
        for (team, owner_player_id, target, producer) in drops {
            // Other residual deliveries still display their existing drop marker.
            let drop_pos = Vec3::new(target.x, 100.0, target.z);
            if let Some(pid) = self.create_object_for_owner_or_team_with_effects(
                PARADROP_PARACHUTE_CONTAINER,
                team,
                owner_player_id,
                drop_pos,
                None,
                presentation_effects,
            ) {
                if let Some(o) = self.objects.get_mut(&pid) {
                    o.work.producer_id = Some(producer);
                    o.release_payload(SpawnedPayloadKind::ParadropParachute, target, Vec3::ZERO);
                }
                self.special_ops.deployments.host_paradrops.parachutes_dropped =
                    self.special_ops.deployments.host_paradrops.parachutes_dropped.saturating_add(1);
            }
        }

        let chutes = payloads.after_release(self);
        let mut destroy = Vec::new();
        for id in chutes {
            let Some(o) = self.objects.get_mut(&id) else {
                continue;
            };
            let mut p = o.get_position();
            let step = o.velocity_per_tick();
            p.y += step.y;
            // The first step is freefall. Limit the descent once the canopy opens.
            if step.y < -2.5 {
                o.set_velocity_per_tick(step.with_y(-2.5));
            }
            if !self.set_owned_object_position_with_effects(id, p, self.timing.frame, presentation_effects) {
                continue;
            }
            if self.struck_ground(p).is_some() {
                destroy.push(id);
            }
        }
        for id in destroy {
            let _ = self.mark_object_for_destruction_with_effects(id, None, presentation_effects);
        }
    }

    #[cfg(test)]
    /// C++ SUPERWEAPON_DaisyCutter / SUPERWEAPON_MOAB jet + bomb.
    /// `findOCL` UpgradeOCL SCIENCE_MOAB upgrades a Daisy call to B3 + MOAB
    /// (DeliveryDistance / PreOpenDistance 160). Explicit Moab tier is kept.
    pub fn spawn_daisy_cutter_flight(
        &mut self,
        source_id: ObjectId,
        target: Vec3,
        tier: crate::game_logic::host_daisy_cutter_flight::DaisyFlightPayloadTier,
    ) -> Option<ObjectId> {
        self.spawn_daisy_cutter_flight_with_effects(
            source_id,
            target,
            tier,
            &mut crate::game_logic::ScriptPresentationEffects::default(),
        )
    }

    pub(crate) fn spawn_daisy_cutter_flight_with_effects(
        &mut self,
        source_id: ObjectId,
        target: Vec3,
        tier: crate::game_logic::host_daisy_cutter_flight::DaisyFlightPayloadTier,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> Option<ObjectId> {
        use crate::game_logic::host_daisy_cutter_flight::DaisyFlightPayloadTier;
        use crate::game_logic::host_ocl_special_power::{find_ocl_name, peel_for_special_power};
        use crate::game_logic::host_replace_object_upgrade::grant_science_for_upgrade;
        use crate::game_logic::{KindOf, ThingTemplate};

        // C++ ObjectCreationList.cpp:264 (DeliverPayloadNugget::create):
        // SUPERWEAPON_DaisyCutter / SUPERWEAPON_MOAB are DeliverPayload
        // nuggets, so the owner Team comes from the invoker's EXACT
        // controlling player (`getControllingPlayer()->getDefaultTeam()`),
        // never a faction-label lookup. Missing primary / dangling controller
        // fail closed exactly like the paradrop sibling above.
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
        edge.y = 160.0;
        let dx = target.x - edge.x;
        let dz = target.z - edge.z;
        // C++ findOCL: first owned UpgradeOCL science wins. SCIENCE_MOAB is
        // granted by Upgrade_AmericaMOAB (same SPECIAL_DAISY_CUTTER click).
        let tier = {
            let unlocked: Vec<String> = self
                .objects
                .get(&source_id)
                .and_then(|obj| self.player_owner_for_host_object(obj))
                .and_then(|pid| self.get_player(pid))
                .map(|p| {
                    let mut names: Vec<String> = p.unlocked_sciences.iter().cloned().collect();
                    names.extend(p.completed_upgrades.iter().cloned());
                    for u in &p.completed_upgrades {
                        if let Some(sci) = grant_science_for_upgrade(u) {
                            names.push(sci.to_string());
                        }
                    }
                    names
                })
                .unwrap_or_default();
            let from_ocl = peel_for_special_power("SuperweaponDaisyCutter")
                .map(|peel| {
                    let ocl =
                        find_ocl_name(&peel, |s| unlocked.iter().any(|u| u.eq_ignore_ascii_case(s)));
                    DaisyFlightPayloadTier::from_ocl_name(ocl)
                })
                .unwrap_or(tier);
            // findOCL SCIENCE_MOAB upgrades Daisy; explicit Moab tier is kept.
            if from_ocl == DaisyFlightPayloadTier::Moab {
                from_ocl
            } else {
                tier
            }
        };
        let transport = tier.transport();
        let bomb = tier.bomb();
        if !self.definitions.templates.contains_key(transport) {
            let mut t = ThingTemplate::new(transport);
            t.set_health(500.0)
                .add_kind_of(KindOf::Aircraft)
                .add_kind_of(KindOf::Vehicle);
            self.definitions.templates.insert(transport.to_string(), t);
        }
        if !self.definitions.templates.contains_key(bomb) {
            let mut t = ThingTemplate::new(bomb);
            t.set_health(100.0).add_kind_of(KindOf::Projectile);
            self.definitions.templates.insert(bomb.to_string(), t);
        }
        // C++ ObjectCreationList.cpp:360: transport on the controlling
        // player's default Team (`newObject(ttn, owner)`).
        let tid = self.create_object_for_owner_or_team_with_effects(
            transport,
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
                edge, target, self.battle.bounds.world_min, self.battle.bounds.world_max, CargoPayload::DaisyCutter(tier),
            )));
            o.set_orientation_with_partition_owner(dz.p_atan2(dx), &mut self.partition_manager);
        }
        self.special_ops.deliveries.daisy_cutter.record_transport(tier);
        let _ = self.create_delivery_radius_decal_with_effects(
            tid,
            target,
            crate::game_logic::special_power_strikes::DAISY_CUTTER_RADIUS_CURSOR,
            presentation_effects,
        );
        Some(tid)
    }

    #[cfg(test)]
    pub fn update_daisy_cutter_flights(&mut self) -> generals_sim::GameLogicResult<()> {
        self.update_daisy_cutter_flights_with_effects(
            &mut crate::game_logic::ScriptPresentationEffects::default(),
        )
    }

    pub(crate) fn update_daisy_cutter_flights_with_effects(
        &mut self,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        use crate::game_logic::combat::DamageType;
        use crate::game_logic::host_daisy_cutter_flight::DaisyFlightPayloadTier;

        let (tids, payloads) = self.collect_delivery_flight_objects(
            Self::BIT_DAISY_CUTTER_FLIGHT,
            |object| matches!(object.cargo_payload(), Some(CargoPayload::DaisyCutter(_))),
            |object| object.effects.payload.daisy_cutter_bomb,
        );
        let mut drops: Vec<(Team, Option<u32>, Vec3, ObjectId, DaisyFlightPayloadTier)> = Vec::new();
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
            let CargoPayload::DaisyCutter(tier) = delivery.payload else {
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
                drops.push((team, owner_player_id, target, producer, tier));
            }
            if at_exit {
                leave.push(id);
            }
        }
        for id in leave {
            self.mark_object_for_destruction_with_effects(id, None, presentation_effects)?;
        }
        for (team, owner_player_id, target, producer, tier) in drops {
            let bomb = tier.bomb();
            let drop_pos = Vec3::new(target.x, 90.0, target.z);
            // C++ ObjectCreationList.cpp:437: `newObject(payloadTmpl, owner)` —
            // the bomb joins the controlling player's default Team.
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
                    let moab_template = (tier == DaisyFlightPayloadTier::Moab)
                        .then(|| bomb.to_string());
                    o.release_payload(
                        SpawnedPayloadKind::DaisyCutter { moab_template }, target, Vec3::ZERO,
                    );
                }
                self.special_ops.deliveries.daisy_cutter.record_drop();
            }
        }

        let bombs = payloads.after_release(self);
        let mut destroy = Vec::new();
        for id in bombs {
            let (pos, producer, team, is_moab) = {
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
                let is_moab = self.daisy_bomb_is_moab(o);
                (p, o.work.producer_id, o.team, is_moab)
            };
            if let Some(impact) = self.struck_ground(pos) {
                let tier = if is_moab {
                    DaisyFlightPayloadTier::Moab
                } else {
                    DaisyFlightPayloadTier::DaisyCutter
                };
                let _ = self.apply_fuel_air_radius_damage_with_effects(
                    id,
                    producer,
                    team,
                    impact,
                    tier.primary_damage(),
                    tier.primary_radius(),
                    DamageType::Explosive,
                    presentation_effects,
                )?;
                if let Some(o) = self.objects.get_mut(&id) {
                    o.ensure_fuel_air_gas_slow_death(self.timing.frame);
                    if o.life.demise.fuel_air_gas_slow_death.is_some() {
                        self.weapons.warheads.fuel_air_gas_reg.record_install();
                    }
                }
                let _ = self.weapons.combat_particles.spawn(
                    CombatParticleKind::DeathExplosion,
                    pos,
                    self.timing.frame,
                    Some(id),
                    None,
                );
                self.special_ops.deliveries.daisy_cutter.record_detonation();
                destroy.push(id);
            }
        }
        for id in destroy {
            self.mark_object_for_destruction_with_effects(id, None, presentation_effects)?;
        }
        Ok(())
    }

    /// Whether a dropped DaisyCutter/MOAB payload resolves to MOAB.
    /// Admitted INI bombs follow authored death modules and producer
    /// OCL/SpecialPower/science; template-name matching applies only when
    /// `receiving_object_definition` is absent.
    fn daisy_bomb_is_moab(&self, bomb: &Object) -> bool {
        if let Some(def) = bomb
            .get_template()
            .modules
            .receiving_object_definition
            .as_deref()
        {
            if object_authors_death_token(def, "moab") {
                return true;
            }
            if object_has_any_die_payload_module(def) {
                return false;
            }
            if let Some(producer) = bomb.work.producer_id.and_then(|pid| self.objects.get(&pid)) {
                if let Some(ocl) =
                    self.receiving_special_power_ocl(producer, "SuperweaponDaisyCutter")
                    && ocl.nuggets().iter().any(|nugget| {
                        matches!(
                            nugget,
                            generals_sim::object_creation_list::ObjectCreationNugget::DeliverPayload(d)
                                if d.payload.iter().any(|p| p.payload_name.to_ascii_lowercase().contains("moab"))
                        )
                    })
                {
                    return true;
                }
                if producer
                    .get_template()
                    .modules
                    .receiving_object_definition
                    .as_deref()
                    .is_some_and(|pdef| {
                        pdef.behavior_modules.iter().any(|m| {
                            m.attribute("SpecialPowerTemplate")
                                .is_some_and(|v| v.to_ascii_lowercase().contains("moab"))
                                || m.attribute("OCL")
                                    .is_some_and(|v| v.to_ascii_lowercase().contains("moab"))
                        })
                    })
                {
                    return true;
                }
                if let Some(pid) = self.player_owner_for_host_object(producer)
                    && let Some(player) = self.roster.players.get(&pid)
                    && player
                        .unlocked_sciences
                        .iter()
                        .any(|s| s.eq_ignore_ascii_case("SCIENCE_MOAB"))
                {
                    return true;
                }
            }
            return false;
        }
        bomb.identity.template_name == "MOAB" || bomb.identity.template_name.contains("MOAB")
    }

    /// C++ OCLSpecialPower.cpp:102-119 + Player.cpp:2729-2733: a bound source's
    /// Anthrax Bomb module resolves the first UpgradeOCL science the owning
    /// player holds, else its own OCL, and the admitted DeliverPayload nugget
    /// carries the payload tier. A missing/unsupported list fails closed.
    fn admitted_anthrax_delivery_tier(
        &self,
        source: &Object,
    ) -> Option<crate::game_logic::host_anthrax_bomb_flight::AnthraxBombPayloadTier> {
        use crate::game_logic::host_anthrax_bomb_flight::{
            ANTHRAX_BOMB_GAMMA_OBJECT, ANTHRAX_BOMB_OBJECT, ANTHRAX_TRANSPORT,
            AnthraxBombPayloadTier,
        };
        use crate::game_logic::host_ocl_special_power::ANTHRAX_BOMB_SPECIAL_POWER;
        use generals_sim::object_creation_list::ObjectCreationNugget;

        let list = self.receiving_special_power_ocl(source, ANTHRAX_BOMB_SPECIAL_POWER)?;
        let [ObjectCreationNugget::DeliverPayload(deliver)] = list.nuggets() else {
            return None;
        };
        if !deliver.transport_name.eq_ignore_ascii_case(ANTHRAX_TRANSPORT)
            || deliver.formation_size != 1
        {
            return None;
        }
        let [payload] = deliver.payload.as_slice() else {
            return None;
        };
        if payload.payload_count != 1 {
            return None;
        }
        if payload.payload_name.eq_ignore_ascii_case(ANTHRAX_BOMB_OBJECT) {
            Some(AnthraxBombPayloadTier::Base)
        } else if payload
            .payload_name
            .eq_ignore_ascii_case(ANTHRAX_BOMB_GAMMA_OBJECT)
        {
            Some(AnthraxBombPayloadTier::Gamma)
        } else {
            None
        }
    }

    #[cfg(test)]
    /// C++ SUPERWEAPON_AnthraxBomb / AnthraxBombGamma GLAJetCargoPlane.
    pub fn spawn_anthrax_bomb_flight(
        &mut self,
        source_id: ObjectId,
        target: Vec3,
    ) -> Option<ObjectId> {
        self.spawn_anthrax_bomb_flight_with_effects(
            source_id,
            target,
            &mut crate::game_logic::ScriptPresentationEffects::default(),
        )
    }

    pub(crate) fn spawn_anthrax_bomb_flight_with_effects(
        &mut self,
        source_id: ObjectId,
        target: Vec3,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> Option<ObjectId> {
        use crate::game_logic::host_anthrax_bomb_flight::{
            ANTHRAX_BOMB_GAMMA_OBJECT, ANTHRAX_TRANSPORT, AnthraxBombPayloadTier,
        };
        use crate::game_logic::host_ocl_special_power::{
            deliver_payload_for_ocl, resolve_anthrax_bomb_ocl,
        };
        use crate::game_logic::{KindOf, ThingTemplate};

        let (team, source_pos, owner_pid, source_template) =
            if let Some(o) = self.objects.get(&source_id) {
                (
                    o.team,
                    o.get_position(),
                    o.owner_player_id,
                    o.identity.template_name.clone(),
                )
            } else {
                (Team::Neutral, target, None, String::new())
            };
        let bound = self
            .objects
            .get(&source_id)
            .is_some_and(|o| o.thing().template.modules.receiving_object_definition.is_some());
        let tier = if bound {
            // Authored path: the module + admitted DeliverPayload decide the
            // tier; no name/science guessing, no fallback.
            self.admitted_anthrax_delivery_tier(self.objects.get(&source_id)?)?
        } else {
            let mut names: Vec<String> = Vec::new();
            if let Some(pid) = owner_pid {
                if let Some(p) = self.roster.players.get(&pid) {
                    names.extend(p.unlocked_sciences.iter().cloned());
                    names.extend(p.completed_upgrades.iter().cloned());
                }
                if let Some(ident) = self.player_template_identity(pid) {
                    names.push(ident.template_name.clone());
                }
            }
            names.push(source_template.clone());
            // C++ Chem_GLACommandCenter default OCL=SUPERWEAPON_AnthraxBombGamma.
            // Leftover findOCL + Chem identity; never hardcode Base.
            let ocl = resolve_anthrax_bomb_ocl(&source_template, names.iter().map(|s| s.as_str()));
            let mut tier = AnthraxBombPayloadTier::from_ocl(&ocl);
            if let Some(deliver) = deliver_payload_for_ocl(&ocl) {
                tier = AnthraxBombPayloadTier::from_ocl(&deliver.ocl_name);
                if deliver
                    .payload
                    .eq_ignore_ascii_case(ANTHRAX_BOMB_GAMMA_OBJECT)
                {
                    tier = AnthraxBombPayloadTier::Gamma;
                }
            }
            tier
        };
        // C++ CREATE_AT_EDGE_NEAR_SOURCE: TerrainLogic::findClosestEdgePoint(owner).
        let mut edge = self.closest_map_edge_point(source_pos);
        edge.y = 150.0;
        let dx = target.x - edge.x;
        let dz = target.z - edge.z;
        if !self.definitions.templates.contains_key(ANTHRAX_TRANSPORT) {
            let mut t = ThingTemplate::new(ANTHRAX_TRANSPORT);
            t.set_health(600.0)
                .add_kind_of(KindOf::Aircraft)
                .add_kind_of(KindOf::Vehicle);
            self.definitions.templates.insert(ANTHRAX_TRANSPORT.to_string(), t);
        }
        let bomb = tier.bomb();
        if !self.definitions.templates.contains_key(bomb) {
            let mut t = ThingTemplate::new(bomb);
            t.set_health(80.0).add_kind_of(KindOf::Projectile);
            self.definitions.templates.insert(bomb.to_string(), t);
        }
        if matches!(tier, AnthraxBombPayloadTier::Gamma)
            && !self.definitions.templates.contains_key(ANTHRAX_BOMB_GAMMA_OBJECT)
        {
            let mut t = ThingTemplate::new(ANTHRAX_BOMB_GAMMA_OBJECT);
            t.set_health(80.0).add_kind_of(KindOf::Projectile);
            self.definitions.templates
                .insert(ANTHRAX_BOMB_GAMMA_OBJECT.to_string(), t);
        }
        // C++ ObjectCreationList.cpp:264/360 (DeliverPayloadNugget::create):
        // bound or not, the transport owner is the source's exact controlling
        // player's default Team — the nugget has no "bound" distinction.
        // A None controller keeps the legacy team-only fallback inside the
        // owner-or-team factory.
        let tid = self.create_object_for_owner_or_team_with_effects(
            ANTHRAX_TRANSPORT,
            team,
            owner_pid,
            edge,
            None,
            presentation_effects,
        )?;
        if let Some(o) = self.objects.get_mut(&tid) {
            o.note_producer(source_id);
            o.status.airborne_target = true;
            o.aircraft.flights.cargo_delivery = Some(Box::new(CargoDelivery::start(
                edge, target, self.battle.bounds.world_min, self.battle.bounds.world_max, CargoPayload::Anthrax(tier),
            )));
            o.movement.target_position = None;
            o.set_orientation_with_partition_owner(dz.p_atan2(dx), &mut self.partition_manager);
        }
        self.special_ops.deliveries.anthrax_bomb.record_transport();
        let _ = self.create_delivery_radius_decal_with_effects(
            tid,
            target,
            crate::game_logic::host_anthrax_bomb_flight::ANTHRAX_DELIVERY_DECAL_RADIUS,
            presentation_effects,
        );
        Some(tid)
    }
}

#[cfg(test)]
mod moab_payload_tests {
    use super::*;
    use std::sync::Arc;

    fn admitted_object(name: &str, body: &str) -> Object {
        let mut parser = crate::assets::IniParser::new();
        parser
            .parse_ini_content(&format!("Object {name}\n{body}\nEnd\n"), "moab.ini")
            .expect("parse object");
        let mut tmpl = ThingTemplate::new(name);
        tmpl.modules.receiving_object_definition =
            Some(Arc::new(parser.get_definition(name).expect("def").clone()));
        Object::new(tmpl, ObjectId(1), Team::USA)
    }

    #[test]
    fn moab_detection_follows_authored_die_modules_and_science_not_name() {
        let mut world = GameLogic::new();

        let decoy = admitted_object(
            "MOAB",
            "Behavior = FireWeaponWhenDeadBehavior DieTag\n  DeathWeapon = DaisyCutterWeapon\nEnd",
        );
        assert!(!world.daisy_bomb_is_moab(&decoy));

        let renamed = admitted_object(
            "RenamedHeavyBomb",
            "Behavior = FireWeaponWhenDeadBehavior DieTag\n  DeathWeapon = MOABDetonationWeapon\nEnd",
        );
        assert!(world.daisy_bomb_is_moab(&renamed));

        let mut player = Player::new(1, Team::USA, "USA", false);
        player.unlocked_sciences.insert("SCIENCE_MOAB".to_string());
        world.add_player(player);
        let mut producer = admitted_object("AmericaCommandCenter", "KindOf = COMMANDCENTER");
        producer.id = ObjectId(10);
        producer.owner_player_id = Some(1);
        world.objects.insert(producer.id, producer);

        let mut blank_bomb = admitted_object("BlankBomb", "KindOf = PROJECTILE");
        blank_bomb.work.producer_id = Some(ObjectId(10));
        assert!(world.daisy_bomb_is_moab(&blank_bomb));

        let bare = Object::new(ThingTemplate::new("MOAB"), ObjectId(2), Team::USA);
        assert!(world.daisy_bomb_is_moab(&bare));
    }
}
