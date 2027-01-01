//! Neutron, Scud, carpet bomb, artillery and A-10 strike flights.

use generals_game_domain::math::PortableMath as _;
use crate::game_logic::host_deliver_payload::{CargoDelivery, CargoPayload};
use super::*;
use crate::game_logic::special_power_strikes::HostSpecialPowerStrikeRegistryMainExt;

impl GameLogic {
    /// A descending strike meets the highest exposed surface in the column.
    /// Keep the deck when water lies below it, even over a deep riverbed.
    pub(crate) fn strike_surface_height(&self, p: Vec3) -> Option<f32> {
        let (solid, surface, _) = self.terrain_surface_and_underwater_at(p);
        match (solid, surface) {
            (Some(floor), Some(level)) => Some(floor.max(level)),
            _ => solid.or(surface),
        }
    }

    #[cfg(test)]
    /// C++ NeutronMissileUpdate::update.
    pub fn update_neutron_missile_flights(&mut self) -> generals_sim::GameLogicResult<()> {
        self.update_neutron_missile_flights_with_effects(
            &mut crate::game_logic::ScriptPresentationEffects::default(),
        )
    }

    pub(crate) fn update_neutron_missile_flights_with_effects(
        &mut self,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        use generals_sim::combat::neutron_missile::{
            NeutronMissileFlightPhase, NeutronMissileWorld,
        };

        if !self.objects.has_neutron_missile_flights() {
            return Ok(());
        }

        // C++ NeutronMissileUpdate::onDie clears the delivery decal even when
        // the missile is killed before its collision/detonation path. Dead
        // neutron bodies no longer reach module update, so sweep them here
        // before the living-flight tick (and before the next rendered frame).
        let dead_neutron: Vec<ObjectId> = self
            .objects
            .registered()
            .filter(|(id, o)| !o.is_alive() && self.objects.neutron_missile_flight(**id).is_some())
            .map(|(id, _)| *id)
            .collect();
        for id in dead_neutron {
            if let Some(o) = self.objects.get_mut(&id)
                && let Some(rd) = o.display.appearance.radius_decal_update.as_mut()
                && !rd.delivery_decal.is_empty()
            {
                rd.kill_radius_decal();
                self.behavior
                    .behavior_modules
                    .radius_decal_update_reg
                    .record_kill(false);
            }
        }

        let ids: Vec<ObjectId> = self
            .objects
            .registered()
            .filter(|(id, o)| o.is_alive() && self.objects.neutron_missile_flight(**id).is_some())
            .map(|(id, _)| *id)
            .collect();
        if ids.is_empty() {
            return Ok(());
        }

        let others: Vec<ObjectId> = self
            .objects
            .registered()
            .filter(|(_, o)| o.is_alive())
            .map(|(id, _)| *id)
            .collect();
        let logic_random = self.timing.logic_random.clone();
        let mut destroy = Vec::new();
        let mut intermediate_hits = 0u32;
        for id in ids {
            let (pos, launcher, sphere, current_transform, launch_transform, launcher_missing, target) = {
                let Some(o) = self.objects.get(&id) else {
                    continue;
                };
                let data = self.objects.neutron_missile_flight(id);
                let launcher = data.and_then(|d| d.launcher_id);
                let launcher_object = launcher.and_then(|lid| self.objects.get(&ObjectId(lid)));
                let launch_transform = launcher_object.map(|launcher_obj| {
                    launcher_obj
                        .projectile_launch_transform(0, 0, presentation_effects.pristine_bones)
                        .unwrap_or_else(|| launcher_obj.get_transform_matrix())
                });
                (
                    o.get_position(),
                    launcher,
                    o.geometry_info().bounding_sphere_radius(),
                    o.get_transform_matrix(),
                    launch_transform,
                    launcher
                        .map(|lid| !self.objects.contains_key(&ObjectId(lid)))
                        .unwrap_or(true),
                    data.map(|d| d.target).unwrap_or(Vec3::ZERO),
                )
            };
            let (
                mut grounded,
                mut phase,
                launch_fx,
                ignition_fx,
                instance_jitter,
                clear_instance_jitter,
                missing_launcher_destroy,
                new_pos,
            ) = {
                let Some((o, data)) = self.objects.object_and_neutron_missile_flight_mut(id) else {
                    continue;
                };
                let was_inter = data.reached_intermediate;
                let tick = data.tick_world_with_rng(
                    pos,
                    self.timing.frame,
                    NeutronMissileWorld {
                        // C++ isAboveTerrain is evaluated after movement; sample
                        // the resulting position below rather than the old XY.
                        terrain_height_y: None,
                        bounding_sphere_radius: Some(sphere),
                        // Collision is evaluated at the post-move position below,
                        // matching the engine collision callback timing.
                        colliding_other: None,
                        current_transform: Some(current_transform),
                        launch_transform,
                        launcher_missing,
                        defer_terrain_check: true,
                    },
                    &mut || logic_random.next_real(-1.0, 1.0),
                );
                if !was_inter && data.reached_intermediate {
                    intermediate_hits += 1;
                }
                let grounded = tick.grounded;
                let phase = tick.phase;
                let new_pos = tick.pos;
                let vel = tick.vel;
                let launch_fx = tick.launch_fx;
                let ignition_fx = tick.ignition_fx;
                let transform = tick.transform;
                let instance_jitter = tick.instance_jitter;
                let clear_instance_jitter = tick.clear_instance_jitter;
                let missing_launcher_destroy = tick.destroyed_missing_launcher;
                let _ = data;
                if launch_fx {
                    o.set_drawable_hidden(false);
                }
                // C++ installs `mx` with the pre-move translation first, then
                // setPosition writes the post-move translation into that pose.
                if let Some(transform) = transform {
                    o.set_transform_matrix_with_partition_owner(
                        transform,
                        self.timing.frame,
                        presentation_effects,
                        &mut self.partition_manager,
                    );
                }
                let _ = o;
                if !self.set_owned_object_position_with_effects(id, new_pos, self.timing.frame, presentation_effects) {
                    continue;
                }
                let Some(o) = self.objects.get_mut(&id) else { continue };
                o.set_velocity_per_tick(vel);
                (
                    grounded,
                    phase,
                    launch_fx,
                    ignition_fx,
                    instance_jitter,
                    clear_instance_jitter,
                    missing_launcher_destroy,
                    new_pos,
                )
            };
            if !grounded && !missing_launcher_destroy {
                // C++ collision callbacks are generated after movement, not at
                // the frame-start position. Terrain is the same post-move test
                // (`!isAboveTerrain` → onCollide(NULL)).
                // C++ PartitionData::collidesWith performs the authored
                // GeometryInfo narrow phase (vertical interval + type-pair
                // collision), then PartitionContactList drops either side with
                // OBJECT_STATUS_NO_COLLISIONS. Do that at the post-move pose.
                let post_collision = others.iter().find_map(|oid| {
                    if *oid == id || launcher == Some(oid.0) {
                        return None;
                    }
                    let projectile = self.objects.get(&id)?;
                    let other = self.objects.get(oid)?;
                    if projectile.status.no_collisions || other.status.no_collisions {
                        return None;
                    }
                    host_geom_collides(projectile, other)
                        .map(|_| oid.0)
                });
                let terrain_y = if self.rules.motion_rules.enhanced() {
                    self.strike_surface_height(new_pos)
                } else {
                    self.terrain_height_at(new_pos)
                }.unwrap_or_else(|| target.y.max(0.0));
                let mut detonate = false;
                if let Some((o, data)) = self.objects.object_and_neutron_missile_flight_mut(id) {
                    if post_collision.is_some() {
                        let _ = data.projectile_handle_collision(post_collision);
                    }
                    if data.is_armed
                        && (matches!(data.phase, NeutronMissileFlightPhase::Dead)
                            // It starts at the mouth of its silo, level with the ground.
                            || new_pos.y <= terrain_y && (data.reached_intermediate
                                || !self.rules.motion_rules.enhanced()
                                || (new_pos - data.launch_pos).with_y(0.).length_squared() > 60. * 60.))
                    {
                        data.phase = NeutronMissileFlightPhase::Dead;
                        detonate = true;
                        o.set_velocity_per_tick(Vec3::ZERO);
                    }
                }
                if detonate {
                    if self.rules.motion_rules.enhanced() && new_pos.y < terrain_y {
                        self.set_owned_object_position_with_effects(
                            id, new_pos.with_y(terrain_y), self.timing.frame, presentation_effects,
                        );
                    }
                    grounded = true;
                    phase = NeutronMissileFlightPhase::Dead;
                }
            }
            if (clear_instance_jitter || instance_jitter.is_some())
                && let Some(view) = presentation_effects.view.as_deref_mut()
            {
                let source = self
                    .current_native_slave_source(id, view.local_player_id())
                    .map_err(|error| {
                        generals_sim::GameLogicError::Configuration(format!(
                            "NeutronMissileUpdate receiving source: {error}"
                        ))
                    })?;
                if clear_instance_jitter {
                    view.set_drawable_instance_transform(&source, None)
                        .map_err(generals_sim::GameLogicError::Configuration)?;
                }
                if let Some(jitter) = instance_jitter {
                    view.set_drawable_instance_transform(
                        &source,
                        Some(glam::Mat4::from_translation(jitter)),
                    )
                    .map_err(generals_sim::GameLogicError::Configuration)?;
                }
            }
            if missing_launcher_destroy {
                // C++ destroyObject on a missing launcher: no kill, no Die modules.
                if let Some(o) = self.objects.get_mut(&id)
                    && let Some(rd) = o.display.appearance.radius_decal_update.as_mut()
                {
                    rd.kill_radius_decal();
                    self.behavior
                        .behavior_modules
                        .radius_decal_update_reg
                        .record_kill(false);
                }
                destroy.push(id);
                continue;
            }
            if launch_fx || ignition_fx {
                // C++ NeutronMissileUpdate.cpp:226/241 FXList::doFXObj after
                // the tilted transform is set. No invented DeathExplosion.
                if launch_fx {
                    let _ = self.dispatch_fx_list_at_host_object_with_effects(
                        generals_sim::combat::neutron_missile::NEUTRON_LAUNCH_FX,
                        id,
                        None,
                        presentation_effects,
                    );
                }
                if ignition_fx {
                    let _ = self.dispatch_fx_list_at_host_object_with_effects(
                        generals_sim::combat::neutron_missile::NEUTRON_IGNITION_FX,
                        id,
                        None,
                        presentation_effects,
                    );
                }
            }
            if grounded || matches!(phase, NeutronMissileFlightPhase::Dead) {
                self.detonate_strike_missile(id, presentation_effects)?;
                if let Some(o) = self.objects.get_mut(&id) {
                    o.fire_create_object_die();
                }
                self.fire_owned_fx_list_die_with_effects(id, presentation_effects);
                self.apply_pending_create_object_die_with_effects(id, presentation_effects)?;
                destroy.push(id);
            }
        }
        for _ in 0..intermediate_hits {
            self.weapons.warheads.neutron_missile_update_reg.record_intermediate();
        }
        for id in destroy {
            let _ = self.mark_object_for_destruction_with_effects(id, None, presentation_effects);
        }
        Ok(())
    }

    /// HeightDie can reach the authored detonation altitude before flight
    /// contacts terrain. Both paths consume the same armed payload exactly once.
    /// Destruction by interception does not pass through either trigger.
    pub(crate) fn detonate_strike_missile(
        &mut self,
        id: ObjectId,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        let Some((o, flight)) = self.objects.object_and_neutron_missile_flight_mut(id) else {
            return Ok(());
        };
        if !flight.is_armed || !o.is_alive() {
            return Ok(());
        }
        flight.is_armed = false;
        flight.phase = generals_sim::combat::neutron_missile::NeutronMissileFlightPhase::Dead;
        let is_cruise = flight.is_cruise;
        let (pos, team, producer) = (o.get_position(), o.team, o.work.producer_id);
        let source = producer.unwrap_or(id);
        o.set_drawable_hidden(true);
        if let Some(rd) = o.display.appearance.radius_decal_update.as_mut()
            && !rd.delivery_decal.is_empty()
        {
            rd.kill_radius_decal();
            self.behavior.behavior_modules.radius_decal_update_reg.record_kill(false);
        }
        if is_cruise {
            use crate::game_logic::combat::DamageType;
            use crate::game_logic::special_power_strikes::{
                CRUISE_MISSILE_DAMAGE, CRUISE_MISSILE_RADIUS, MOAB_FLAME_DAMAGE,
            };
            self.apply_fuel_air_radius_damage_with_effects(
                id,
                producer,
                team,
                pos,
                CRUISE_MISSILE_DAMAGE,
                CRUISE_MISSILE_RADIUS,
                DamageType::Explosive,
                presentation_effects,
            )?;
            self.apply_fuel_air_radius_damage_with_effects(
                id,
                producer,
                team,
                pos,
                MOAB_FLAME_DAMAGE,
                CRUISE_MISSILE_RADIUS,
                DamageType::Flame,
                presentation_effects,
            )?;
        } else {
            {
                let frame = self.timing.frame;
                #[cfg(feature = "game_client")]
                {
                    let fx_operation_environment = self.observe_object_fx_environment();
                    let player = self.local_player_id();
                    let receiver = &mut self.special_ops.special_power_strikes;
                    Self::with_object_fx_services(
                        &mut self.view.session_view,
                        &mut self.queued_audio_events,
                        player,
                        self.services.world_services.shroud(),
                        presentation_effects,
                        &fx_operation_environment,
                        self.services.world_services.terrain(),
                        &self.pathfinding_system.grid,
                        &self.timing.logic_random,
                        |view| {
                            receiver.spawn_neutron_slow_death_field_with_view(
                                source, team, pos, frame, 0, view,
                            )
                        },
                    )
                }
                #[cfg(not(feature = "game_client"))]
                {
                    self.special_ops.special_power_strikes.spawn_neutron_slow_death_field(
                        source, team, pos, frame, 0,
                    )
                }
            };
            // C++ SlowDeath detonation carries the impact sound (FXList
            // audio at the blast position) — the registry blob that also
            // queues it is suppressed for live delivery.
            self.queue_audio_event(
                crate::game_logic::AudioEventRequest::new(
                    crate::game_logic::special_power_strikes::HostSuperweaponKind::NuclearMissile
                        .impact_audio())
                .with_position(pos)
                .with_priority(200),
            );
        }
        self.weapons.warheads.neutron_missile_update_reg.record_ground();
        Ok(())
    }

    #[cfg(test)]
    /// C++ ScudStormMissile MissileAIUpdate ballistic residual tick.
    pub fn update_scud_storm_missile_flights(&mut self) -> generals_sim::GameLogicResult<()> {
        self.update_scud_storm_missile_flights_with_effects(
            &mut crate::game_logic::ScriptPresentationEffects::default(),
        )
    }

    pub(crate) fn update_scud_storm_missile_flights_with_effects(
        &mut self,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        use crate::game_logic::combat::DamageType;
        use crate::game_logic::special_power_strikes::{
            SCUD_STORM_PRIMARY_RADIUS, SCUD_STORM_SECONDARY_RADIUS,
        };

        // ClipSize staggered launches.
        self.spawn_due_scud_storm_missiles_with_effects(presentation_effects);

        let ids: Vec<ObjectId> = self
            .objects
            .registered()
            .filter(|(_, o)| o.aircraft.flights.scud_storm_missile_flight.is_some() && o.is_alive())
            .map(|(id, _)| *id)
            .collect();
        let mut destroy = Vec::new();
        for id in ids {
            let (pos, ground) = {
                let Some(o) = self.objects.get(&id) else {
                    continue;
                };
                (o.get_position(), o.motion.surface.ground_height)
            };
            let terrain_y = self.terrain_height_at(pos).unwrap_or(ground);
            let surface = self.ground_or_structure_height_at(pos, terrain_y);
            let structure_h = (surface - terrain_y).max(0.0);
            let (grounded, ignition_fx, target, producer) = {
                let Some(o) = self.objects.get_mut(&id) else {
                    continue;
                };
                let pos = o.get_position();
                let producer = o.work.producer_id;
                let Some(data) = o.aircraft.flights.scud_storm_missile_flight.as_mut() else {
                    continue;
                };
                let target = data.target;
                let tick = data.tick_at_surface(pos, self.timing.frame, terrain_y, structure_h);
                let grounded = tick.grounded;
                let ignition_fx = tick.ignition_fx;
                let new_pos = tick.pos;
                let vel = tick.vel;
                let _ = data;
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
                (grounded, ignition_fx, target, producer)
            };
            if ignition_fx {
                // C++ MissileAIUpdate.cpp:451-474 doIgnitionState doFXObj.
                // No invented DeathExplosion at ignition.
                let _ = self.dispatch_fx_list_at_host_object_with_effects(
                    crate::game_logic::special_power_strikes::SCUD_STORM_MISSILE_IGNITION_FX,
                    id,
                    None,
                    presentation_effects,
                );
                self.weapons.warheads.scud_storm_missile_flight_reg.record_ignition();
            } else if !grounded {
                // ScudMissileExhaust residual (trail honesty; sparse spawn).
                if self.timing.frame.is_multiple_of(5) {
                    let p = self
                        .objects
                        .get(&id)
                        .map(|o| o.get_position())
                        .unwrap_or(Vec3::ZERO);
                    let _ = self.weapons.combat_particles.spawn(
                        CombatParticleKind::DeathExplosion,
                        p,
                        self.timing.frame,
                        Some(id),
                        None,
                    );
                    self.weapons.warheads.scud_storm_missile_flight_reg.record_exhaust();
                }
            }
            if grounded {
                // Retire before damage callbacks can re-enter the update.
                if let Some(object) = self.objects.get_mut(&id) {
                    object.aircraft.flights.scud_storm_missile_flight = None;
                }
                let team = self
                    .objects
                    .get(&id)
                    .map(|o| o.team)
                    .unwrap_or(Team::Neutral);
                // Resolve Anthrax Beta/Gamma from producer owner sciences/upgrades.
                use crate::game_logic::special_power_strikes::ScudStormAnthraxTier;
                let anthrax = {
                    let mut names: Vec<String> = Vec::new();
                    if let Some(pid) = producer
                        && let Some(o) = self.objects.get(&pid)
                    {
                        // C++ getControllingPlayer()->hasScience, not faction union.
                        if let Some(owner) = self.player_owner_for_host_object(o)
                            && let Some(p) = self.get_player(owner)
                        {
                            names.extend(p.unlocked_sciences.iter().cloned());
                        }
                    }
                    // Also accept Upgrade_ naming via sciences list.
                    ScudStormAnthraxTier::highest_from_upgrades(names.iter().map(|s| s.as_str()))
                };
                // ScudStormDamageWeapon primary + secondary residual at scatter impact.
                // Chem_GLAScudStorm residual: primary is anthrax warhead (no HE primary).
                let source = producer.unwrap_or(id);
                let chem_primary = producer
                    .and_then(|pid| self.objects.get(&pid))
                    .is_some_and(scud_producer_uses_chem_primary);
                if chem_primary {
                    // Toxin primary blast (use secondary damage as toxin splash).
                    self.apply_fuel_air_radius_damage_with_effects(
                        id,
                        producer,
                        team,
                        target,
                        anthrax
                            .secondary_damage()
                            .max(anthrax.primary_damage() * 0.4),
                        SCUD_STORM_SECONDARY_RADIUS,
                        DamageType::Toxin,
                        presentation_effects,
                    )?;
                } else {
                    self.apply_fuel_air_radius_damage_with_effects(
                        id,
                        producer,
                        team,
                        target,
                        anthrax.primary_damage(),
                        SCUD_STORM_PRIMARY_RADIUS,
                        DamageType::Explosive,
                        presentation_effects,
                    )?;
                    self.apply_fuel_air_radius_damage_with_effects(
                        id,
                        producer,
                        team,
                        target,
                        anthrax.secondary_damage(),
                        SCUD_STORM_SECONDARY_RADIUS,
                        DamageType::Explosive,
                        presentation_effects,
                    )?;
                }
                // DeathFire OCL poison field (OCL_PoisonFieldLarge / upgraded).
                let _ = self
                    .special_ops.special_power_strikes
                    .spawn_scud_poison_field_with_tier(
                        source, team, target, self.timing.frame, 0, anthrax,
                    );
                self.weapons.warheads.scud_storm_missile_flight_reg.record_ground();
                destroy.push(id);
            }
        }
        for id in destroy {
            let _ = self.mark_object_for_destruction_with_effects(id, None, presentation_effects);
        }
        Ok(())
    }

    /// Retail DeliverPayload payload object per carpet-bomb faction OCL:
    /// SUPERWEAPON_CarpetBomb / AirF use `CarpetBomb`, the China OCL uses
    /// `ChinaCarpetBomb` (whose FireWeaponWhenDead DeathWeapon is the
    /// radius-75 ChinaCarpetBombWeapon instead of the radius-50 USA warhead).
    fn ensure_carpet_bomb_payload_template(
        &mut self,
        payload_object: &str,
        tier: crate::game_logic::special_power_strikes::CarpetBombFactionTier,
    ) {
        use crate::game_logic::native_lifecycle_definition::{
            HeightDieDefinition, NativeLifecycleDefinition, NativeLifecycleKind,
        };
        use crate::game_logic::{KindOf, ThingTemplate};

        if self.definitions.templates.contains_key(payload_object) {
            return;
        }
        let mut template = ThingTemplate::new(payload_object);
        template.set_health(100.0).add_kind_of(KindOf::Projectile);
        // Retail WeaponObjects.ini CarpetBomb / ChinaCarpetBomb
        // modules: HeightDieUpdate TargetHeight 1 plus
        // FireWeaponWhenDeadBehavior DeathWeapon. INI-loaded templates carry
        // these from data; this fallback arms the same native lifecycle so
        // the bomb dies through HeightDie and its own death weapon.
        template.modules.native_lifecycle_definitions = Some(
            vec![NativeLifecycleDefinition {
                module_tag: None,
                kind: NativeLifecycleKind::HeightDie(HeightDieDefinition {
                    target_height: 1.0,
                    target_height_includes_structures: false,
                    only_when_moving_down: false,
                    destroy_attached_particles_at_height: -1.0,
                    snap_to_ground_on_death: false,
                    initial_delay: 0,
                }),
            }]
            .into_boxed_slice(),
        );
        let weapon = match tier {
            crate::game_logic::special_power_strikes::CarpetBombFactionTier::China => {
                "ChinaCarpetBombWeapon"
            }
            _ => crate::game_logic::special_power_strikes::CARPET_BOMB_WEAPON_NAME,
        };
        let module = crate::assets::ini_parser::BehaviorModuleDefinition {
            class_name: "FireWeaponWhenDeadBehavior".to_string(),
            module_tag: None,
            attributes: [
                ("StartsActive".to_string(), "Yes".to_string()),
                ("DeathWeapon".to_string(), weapon.to_string()),
            ]
            .into_iter()
            .collect(),
        };
        if let Some(metadata) =
            crate::game_logic::host_temporary_weapon_behavior::parse_fire_weapon_when_dead_metadata(
                &module, 0,
            )
        {
            template.weapons.fire_weapon_when_dead_behaviors.push(metadata);
        }
        self.definitions.templates.insert(payload_object.to_string(), template);
    }

    #[cfg(test)]
    /// C++ SUPERWEAPON_CarpetBomb DeliverPayload.
    pub fn spawn_carpet_bomb_flight(
        &mut self,
        source_id: ObjectId,
        target: Vec3,
        tier: crate::game_logic::special_power_strikes::CarpetBombFactionTier,
    ) -> Option<ObjectId> {
        self.spawn_carpet_bomb_flight_with_effects(
            source_id,
            target,
            tier,
            &mut crate::game_logic::ScriptPresentationEffects::default(),
        )
    }

    pub(crate) fn spawn_carpet_bomb_flight_with_effects(
        &mut self,
        source_id: ObjectId,
        target: Vec3,
        tier: crate::game_logic::special_power_strikes::CarpetBombFactionTier,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> Option<ObjectId> {
        use crate::game_logic::{KindOf, ThingTemplate};

        // C++ ObjectCreationList.cpp:264 (DeliverPayloadNugget::create):
        // SUPERWEAPON_CarpetBomb / AirF_SUPERWEAPON_CarpetBomb /
        // SUPERWEAPON_ChinaCarpetBomb are DeliverPayload nuggets, so the owner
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
        let transport = tier.transport();
        if !self.definitions.templates.contains_key(transport) {
            let mut t = ThingTemplate::new(transport);
            t.set_health(500.0)
                .add_kind_of(KindOf::Aircraft)
                .add_kind_of(KindOf::Vehicle);
            self.definitions.templates.insert(transport.to_string(), t);
        }
        // C++ ObjectCreationList.cpp:360: the transport is created on the
        // invoker's controlling player's default Team (`newObject(ttn, owner)`).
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
            o.aircraft.flights.cargo_delivery = Some(Box::new(CargoDelivery::start(
                edge, target, self.battle.bounds.world_min, self.battle.bounds.world_max, CargoPayload::CarpetBombs,
            )));
            o.set_orientation_with_partition_owner(dz.p_atan2(dx), &mut self.partition_manager);
        }
        self.special_ops.deliveries.carpet_bomb.record_transport();
        // C++ ObjectCreationList.cpp:374-437: the DeliverPayload nugget
        // pre-creates every payload object with the transport's owner, sets
        // the transport as producer, and contains it on the transport.
        // Ownership is fixed at launch; it is never re-read at drop time.
        let transport_owner = self
            .objects
            .get(&tid)
            .and_then(|transport| transport.owner_player_id)
            .or(source_owner_player_id);
        let payload_object = carpet_bomb_payload_object_for_tier(tier);
        self.ensure_carpet_bomb_payload_template(payload_object, tier);
        let mut payload_ids = Vec::new();
        for _ in 0..tier.bomb_count() {
            if let Some(bid) = self.create_object_for_owner_or_team_with_effects(
                payload_object,
                team,
                transport_owner,
                edge,
                None,
                presentation_effects,
            ) {
                if let Some(o) = self.objects.get_mut(&bid) {
                    o.work.producer_id = Some(tid);
                    o.transit.contained_by = Some(tid);
                    o.effects.payload.carpet_bomb_payload = true;
                }
                payload_ids.push(bid.0);
            }
        }
        self.special_ops.deliveries.carpet_bomb.register_delivery(
            crate::game_logic::host_carpet_bomb_flight::CarpetBombTransportDelivery::new(
                tid.0,
                source_id.0,
                team,
                target,
                tier,
                payload_ids,
            ),
        );
        // C++ DeliverPayloadAIUpdate::deliverPayload createRadiusDecal (formation 0).
        let _ = self.create_delivery_radius_decal_with_effects(
            tid,
            target,
            tier.delivery_decal_radius(),
            presentation_effects,
        );
        Some(tid)
    }

    #[cfg(test)]
    pub fn update_carpet_bomb_flights(&mut self) -> generals_sim::GameLogicResult<()> {
        self.update_carpet_bomb_flights_with_effects(
            &mut crate::game_logic::ScriptPresentationEffects::default(),
        )
    }

    pub(crate) fn update_carpet_bomb_flights_with_effects(
        &mut self,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        use crate::game_logic::special_power_strikes::{
            CARPET_BOMB_DROP_OFFSET_Z, CARPET_BOMB_DROP_VARIANCE_X, CARPET_BOMB_DROP_VARIANCE_Y,
        };

        // Move transports. C++ HeadOffMapState + CleanUpState: fly off then destroy.
        let tids: Vec<ObjectId> = self
            .objects
            .registered()
            .filter(|(_, o)| o.cargo_payload() == Some(CargoPayload::CarpetBombs) && o.is_alive())
            .map(|(id, _)| *id)
            .collect();
        let mut leave = Vec::new();
        for id in tids {
            let Some(o) = self.objects.get_mut(&id) else {
                continue;
            };
            let pos = o.get_position();
            let Some(delivery) = o.aircraft.flights.cargo_delivery.as_mut() else {
                continue;
            };
            if delivery.payload != CargoPayload::CarpetBombs {
                continue;
            }
            let step = delivery.advance(pos);
            let (new_pos, vel, at_exit) = (step.position, step.velocity, step.off_map);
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
            if at_exit {
                leave.push(id);
            }
        }
        for id in leave {
            let _ = self.mark_object_for_destruction_with_effects(id, None, presentation_effects);
        }

        // C++ DeliveringState: payload is pre-created and contained on the
        // transport. A dead bomber destroys its still-contained payload with
        // it; live transports release one item per DropDelay after DoorDelay.
        let logic_random = self.timing.logic_random.clone();
        let mut release_plan: Vec<(u32, Vec3, Vec3)> = Vec::new();
        let mut dead_transport_payloads: Vec<u32> = Vec::new();
        let mut finished_transports: Vec<u32> = Vec::new();
        for delivery in &mut self.special_ops.deliveries.carpet_bomb.deliveries {
            if delivery.is_done() {
                finished_transports.push(delivery.transport_id);
                continue;
            }
            let transport_id = ObjectId(delivery.transport_id);
            let Some(transport) = self
                .objects
                .get(&transport_id)
                .filter(|actor| actor.is_alive())
            else {
                // C++ contained items are destroyed with their transport.
                dead_transport_payloads.extend(
                    delivery
                        .payload_ids
                        .iter()
                        .skip(delivery.next_payload as usize)
                        .copied(),
                );
                delivery.phase =
                    crate::game_logic::host_carpet_bomb_flight::CarpetBombDeliveryPhase::Done;
                finished_transports.push(delivery.transport_id);
                continue;
            };
            let transport_pos = transport.get_position();
            let in_band = delivery.in_delivery_band(transport_pos);
            if let Some(payload_id) = delivery.advance(in_band) {
                release_plan.push((payload_id, transport_pos, delivery.target));
            }
            if delivery.is_done() {
                finished_transports.push(delivery.transport_id);
            }
        }
        for payload in dead_transport_payloads {
            let _ = self.mark_object_for_destruction_with_effects(
                ObjectId(payload),
                None,
                presentation_effects,
            );
        }
        for (payload_id, transport_pos, target) in release_plan {
            let bid = ObjectId(payload_id);
            // C++ DeliveringState::update (DeliverPayloadAIUpdate.cpp:721-731):
            // release position is the item (transport) position plus one
            // logic-RNG draw per nonzero DropVariance axis in x/y/z order.
            // Retail Z variance is 0, so no vertical draw is consumed.
            // C++ x/y are the horizontal plane (host x/z); DropOffset Z:-2 is
            // vertical (host y).
            let mut pos = transport_pos;
            pos.x += logic_random.next_real(
                -CARPET_BOMB_DROP_VARIANCE_X,
                CARPET_BOMB_DROP_VARIANCE_X,
            );
            pos.z += logic_random.next_real(
                -CARPET_BOMB_DROP_VARIANCE_Y,
                CARPET_BOMB_DROP_VARIANCE_Y,
            );
            pos.y += CARPET_BOMB_DROP_OFFSET_Z;
            if let Some(o) = self.objects.get_mut(&bid) {
                o.transit.contained_by = None;
                o.release_payload(SpawnedPayloadKind::CarpetBomb, target, Vec3::ZERO);
            }
            if self.set_owned_object_position_with_effects(
                bid,
                pos,
                self.timing.frame,
                presentation_effects,
            ) {
                self.special_ops.deliveries.carpet_bomb.record_drop();
            }
        }
        // C++ DeliveringState success → HeadOffMapState (not while payload remains).
        let finished: std::collections::HashSet<u32> = finished_transports.into_iter().collect();
        let mark: Vec<ObjectId> = self
            .objects
            .registered()
            .filter(|(_, o)| o.cargo_payload() == Some(CargoPayload::CarpetBombs))
            .map(|(id, _)| *id)
            .collect();
        for id in mark {
            let Some(o) = self.objects.get_mut(&id) else {
                continue;
            };
            if let Some(delivery) = o.aircraft.flights.cargo_delivery.as_mut()
                && finished.contains(&id.0)
            {
                delivery.flight.finish_delivery();
            }
        }

        // C++: released payloads are real objects whose own modules finish
        // the lifecycle. PhysicsBehavior residual falls; HeightDieUpdate
        // (TargetHeight 1) kills the bomb at ground contact through the
        // native lifecycle tick, and FireWeaponWhenDeadBehavior fires the
        // authored DeathWeapon (CarpetBombWeapon / ChinaCarpetBombWeapon)
        // from the dying payload itself. There is no manual radius damage.
        let bombs: Vec<ObjectId> = self
            .objects
            .registered()
            .filter(|(_, o)| {
                o.effects.payload.carpet_bomb_payload && o.transit.contained_by.is_none() && o.is_alive()
            })
            .map(|(id, _)| *id)
            .collect();
        for id in bombs {
            let Some(o) = self.objects.get_mut(&id) else {
                continue;
            };
            if !o.is_alive() || !o.effects.payload.carpet_bomb_payload {
                continue;
            }
            let mut p = o.get_position();
            p.y += o.velocity_per_tick().y;
            let _ = o;
            let _ = self.set_owned_object_position_with_effects(
                id,
                p,
                self.timing.frame,
                presentation_effects,
            );
        }
        // Impact accounting: a released payload whose object died
        // (native HeightDie kill) or left the world completed its warhead
        // lifecycle exactly once.
        let mut completed = Vec::new();
        let carpet = &self.special_ops.deliveries.carpet_bomb;
        for delivery in &carpet.deliveries {
            for &payload in delivery
                .payload_ids
                .iter()
                .take(delivery.next_payload as usize)
            {
                if carpet.impact_counted.contains(&payload) {
                    continue;
                }
                let actor = self.objects.get(&ObjectId(payload));
                if actor.is_none_or(|actor| !actor.is_alive()) {
                    // Retain the owning delivery's target as the fallback.
                    // Re-scanning all deliveries by id can select an older wave.
                    completed.push((
                        payload,
                        actor.map_or(delivery.target, |actor| actor.get_position()),
                    ));
                }
            }
        }
        for (payload, epicenter) in completed {
            self.special_ops.deliveries.carpet_bomb.impact_counted.push(payload);
            self.special_ops.deliveries.carpet_bomb.record_impact();
            // Strike bookkeeping: the authored warhead applies its
            // own damage through the weapon pipeline, so exact per-wave
            // damage statistics are no longer invented here; wave counting
            // still completes the queued strike.
            let final_wave = self.special_ops.deliveries.carpet_bomb.impacts
                >= self.special_ops.deliveries.carpet_bomb.bombs_scheduled;
            self.special_ops.special_power_strikes.credit_live_flight_impact(
                crate::game_logic::special_power_strikes::HostSuperweaponKind::CarpetBomb,
                0.0,
                0,
                0,
                1,
                final_wave,
                epicenter,
            );
        }
        Ok(())
    }

    #[cfg(test)]
    /// C++ SUPERWEAPON_A10ThunderboltMissileStrike DeliverPayload.
    /// CREATE_AT_EDGE_NEAR_SOURCE + FormationSize 1/2/3 AmericaJetA10Thunderbolt.
    pub fn spawn_a10_strike_flight(
        &mut self,
        source_id: ObjectId,
        target: Vec3,
        tier: crate::game_logic::special_power_strikes::A10StrikeScienceTier,
    ) -> Option<ObjectId> {
        self.spawn_a10_strike_flight_for_delivery_with_effects(
            source_id,
            target,
            tier,
            None,
            &mut crate::game_logic::ScriptPresentationEffects::default(),
        )
    }

    pub(crate) fn spawn_a10_strike_flight_for_strike_with_effects(
        &mut self,
        source_id: ObjectId,
        target: Vec3,
        tier: crate::game_logic::special_power_strikes::A10StrikeScienceTier,
        strike_id: u32,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> Option<ObjectId> {
        self.spawn_a10_strike_flight_for_delivery_with_effects(
            source_id,
            target,
            tier,
            Some(strike_id),
            presentation_effects,
        )
    }

    pub(super) fn spawn_a10_strike_flight_for_delivery_with_effects(
        &mut self,
        source_id: ObjectId,
        target: Vec3,
        tier: crate::game_logic::special_power_strikes::A10StrikeScienceTier,
        strike_id: Option<u32>,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> Option<ObjectId> {
        use generals_sim::a10_flight::A10Flight;
        use crate::game_logic::special_power_strikes::{
            A10_FORMATIONION_SPACING, A10_STRIKE_SPECIAL_POWER, A10_TRANSPORT,
        };
        use crate::game_logic::{KindOf, ThingTemplate};
        use generals_sim::object_creation_list::{DeliverPayloadNugget, ObjectCreationNugget};

        let source = self.objects.get(&source_id).filter(|source| source.is_alive())?;
        let owner = source.owner_player_id?;
        let source_identity = source.display.visual_draw_identity_token.clone();
        let source_pos = source.get_position();
        let authored_list = if source.authors_behavior_module("OCLSpecialPower") {
            Some(self.receiving_special_power_ocl(source, A10_STRIKE_SPECIAL_POWER)?)
        } else {
            None
        };
        let definition = if let Some(list) = &authored_list {
            let [ObjectCreationNugget::DeliverPayload(delivery)] = list.nuggets() else { return None };
            Some(delivery)
        } else {
            None
        };
        let jets = i32::try_from(definition.map_or(tier.formation_size(), |n| n.formation_size)).ok()?;
        let delivery_id = self.special_ops.deliveries.a10_strike.begin_delivery(source_id, tier, strike_id)?;
        use crate::game_logic::host_deliver_payload::find_closest_edge_point_residual;
        let edge = if definition.is_some() {
            let mut edge = find_closest_edge_point_residual(
                source_pos, self.battle.bounds.world_min.x, self.battle.bounds.world_min.z,
                self.battle.bounds.world_max.x, self.battle.bounds.world_max.z, 0.0,
            );
            edge.y = self.raw_terrain_ground_height_at(edge);
            edge
        } else {
            self.closest_map_edge_point(source_pos)
        };
        let dir = (target - edge).with_y(0.0).try_normalize().unwrap_or(Vec3::X);
        let primary = Vec3::new(edge.x, edge.z, edge.y);
        let secondary = Vec3::new(target.x, target.z, target.y);
        let transport_name = definition.map_or(A10_TRANSPORT, |n| n.transport_name.as_str());
        if definition.is_none()
            && self.definitions.object_content.receiving_module_content.is_none()
            && !self.definitions.templates.contains_key(transport_name)
        {
            let mut template = ThingTemplate::new(transport_name);
            template.set_health(600.0).add_kind_of(KindOf::Aircraft).add_kind_of(KindOf::Vehicle);
            self.definitions.templates.insert(transport_name.into(), template);
        }
        let mut first = None;
        for index in 0..jets {
            if !self.objects.get(&source_id).is_some_and(|source| {
                std::sync::Arc::ptr_eq(&source.display.visual_draw_identity_token, &source_identity)
            }) {
                break;
            }
            let (mut launch, move_to, aim, yaw) = if let Some(nugget) = definition {
                let error = (index > 0 && nugget.error_radius > 1.0).then(|| {
                    (
                        self.timing.logic_random.next_real(0.0, nugget.error_radius),
                        self.timing.logic_random.next_real(0.0, std::f32::consts::TAU),
                    )
                });
                let pose = DeliverPayloadNugget::formation_flight_pose(
                    &primary, &secondary, index, jets, nugget.formation_spacing,
                    nugget.convergence_factor, nugget.data.dist_to_target, error,
                );
                let to_host = |pos: Vec3| Vec3::new(pos.x, pos.z, pos.y);
                (to_host(pose.start_pos), to_host(pose.move_to_pos), to_host(pose.target_pos), pose.orient)
            } else {
                // Direct, template-only callers retain their existing layout.
                let lateral = (index as f32 - (jets as f32 - 1.0) * 0.5) * A10_FORMATIONION_SPACING;
                let offset = Vec3::new(-dir.z, 0.0, dir.x) * lateral;
                (edge + offset, target, target, dir.z.p_atan2(dir.x))
            };
            let heading = Vec3::new(yaw.p_cos(), 0.0, yaw.p_sin());
            let exit = crate::game_logic::host_deliver_payload::head_off_map_exit_point_residual(
                launch, heading.x, heading.z,
                self.battle.bounds.world_min.x, self.battle.bounds.world_min.z, self.battle.bounds.world_max.x, self.battle.bounds.world_max.z,
            );
            let Some(tid) = self.create_object_for_player_with_effects(
                transport_name, owner, launch, None, presentation_effects,
            ) else {
                break;
            };
            let Some(object) = self.objects.get_mut(&tid) else {
                break;
            };
            let generation = object.display.visual_object_generation;
            let epoch = self.view.visual_world_epoch;
            let mut data = A10Flight::new(launch, aim, exit);
            data.move_to = move_to;
            data.map_min = self.battle.bounds.world_min;
            data.map_max = self.battle.bounds.world_max;
            if let Some(nugget) = definition {
                data.delivery_distance = nugget.data.dist_to_target;
                data.pre_open_distance = nugget.data.pre_open_distance;
                data.prev_dist_sq = 0.0;
                if nugget.delay_delivery_frames_max > 0 {
                    let max_delay = nugget.delay_delivery_frames_max.min(i32::MAX as u32) as i32;
                    let delay = self.timing.logic_random.next_int(0, max_delay) as u32;
                    data.delay_until = Some(self.timing.frame.wrapping_add(delay));
                }
            }
            object.note_producer(source_id);
            object.set_script_targetable(true);
            object.bind_special_power_completion_creator(if index == 0 {
                source_id.0
            } else {
                generals_game_domain::primitives::INVALID_ID
            });
            object.set_orientation_with_partition_owner(yaw, &mut self.partition_manager);
            if definition.is_some_and(|nugget| nugget.start_at_max_speed)
                && object.authors_behavior_module("PhysicsBehavior")
                && let Some(locomotor) = object
                    .motion
                    .locomotor
                    .selected_locomotor_definition
                    .as_deref()
            {
                let speed = locomotor.movement.max_speed;
                object.apply_motive_force(
                    heading * speed * object.physics_get_mass(),
                    self.timing.frame,
                );
            }
            if definition.is_some_and(|nugget| nugget.start_at_preferred_height) {
                let preferred = object.motion.locomotor.loco_preferred_height;
                launch.y = self.raw_terrain_ground_height_at(launch) + preferred;
                if !self.set_owned_object_position_with_effects(tid, launch, self.timing.frame, presentation_effects) {
                    continue;
                }
            }
            if !self.spawn_identity_matches(tid, generation, epoch) {
                continue;
            }
            data.launch = launch;
            let Some(transport) = self.objects.get_mut(&tid) else {
                continue;
            };
            let registry = &mut self.special_ops.deliveries.a10_strike;
            let admitted = registry.bind_transport(delivery_id, tid);
            if !admitted
                || !registry.bind_transport_lifetime(
                    delivery_id,
                    tid,
                    &transport.display.visual_draw_identity_token,
                )
            {
                // A reused id can still belong to an earlier delivery. Only
                // retire our own admission, never the prior carrier's work.
                if admitted {
                    registry.note_transport_exit(delivery_id, tid);
                }
                log::warn!("Cannot bind A10 transport {tid:?} to delivery {delivery_id:?}");
                if let Err(error) = self.destroy_object_with_effects(tid, presentation_effects) {
                    log::error!("Failed to remove unbound A10 transport {tid:?}: {error:?}");
                }
                break;
            }
            transport.aircraft.flights.a10_strike_transport = Some(Box::new(data));
            if first.is_none() {
                first = Some(tid);
                if let Some(nugget) = definition {
                    self.create_authored_delivery_decal(tid, aim, &nugget.data, presentation_effects);
                } else {
                    let _ = self.create_delivery_radius_decal_with_effects(
                        tid, target, crate::game_logic::special_power_strikes::A10_DELIVERY_DECAL_RADIUS,
                        presentation_effects,
                    );
                }
            }
        }
        let _ = self
            .special_ops.deliveries.a10_strike
            .finish_delivery_launch(delivery_id);
        first
    }

    /// C++ TerrainLogic::findClosestEdgePoint (world_min/max).
    pub fn closest_map_edge_point(&self, pos: Vec3) -> Vec3 {
        let min = self.battle.bounds.world_min;
        let max = self.battle.bounds.world_max;
        let dl = (pos.x - min.x).abs();
        let dr = (max.x - pos.x).abs();
        let db = (pos.z - min.z).abs();
        let dt = (max.z - pos.z).abs();
        let m = dl.min(dr).min(db).min(dt);
        if (m - dl).abs() <= f32::EPSILON {
            Vec3::new(min.x, 160.0, pos.z.clamp(min.z, max.z))
        } else if (m - dr).abs() <= f32::EPSILON {
            Vec3::new(max.x, 160.0, pos.z.clamp(min.z, max.z))
        } else if (m - db).abs() <= f32::EPSILON {
            Vec3::new(pos.x.clamp(min.x, max.x), 160.0, min.z)
        } else {
            Vec3::new(pos.x.clamp(min.x, max.x), 160.0, max.z)
        }
    }

    #[cfg(test)]
    pub fn update_a10_strike_flights(&mut self) -> generals_sim::GameLogicResult<()> {
        self.update_a10_strike_flights_with_effects(
            &mut crate::game_logic::ScriptPresentationEffects::default(),
        )
    }
}

/// Whether a Scud Storm launcher fires an anthrax/toxin primary warhead.
/// Admitted INI definitions are checked strictly via authored role/side,
/// weapons, and OCLs; template-name matching applies only to bare fixtures.
fn scud_producer_uses_chem_primary(producer: &Object) -> bool {
    if let Some(def) = producer
        .get_template()
        .modules
        .receiving_object_definition
        .as_deref()
    {
        if producer.plays(crate::game_logic::Role::ToxinGeneral) {
            return true;
        }
        let has_chem_weapon = def.weapon_sets.iter().any(|set| {
            [&set.primary_weapon, &set.secondary_weapon, &set.tertiary_weapon]
                .into_iter()
                .flatten()
                .any(|w| {
                    let lower = w.to_ascii_lowercase();
                    lower.contains("chem_") || lower.contains("anthrax") || lower.contains("toxin")
                })
        });
        let has_chem_ocl = def.behavior_modules.iter().any(|m| {
            m.class_name.eq_ignore_ascii_case("OCLSpecialPower")
                && m.attribute("OCL").is_some_and(|ocl| {
                    let lower = ocl.to_ascii_lowercase();
                    lower.contains("chem_") || lower.contains("anthrax") || lower.contains("toxin")
                })
        });
        return has_chem_weapon || has_chem_ocl;
    }
    let lower = producer.identity.template_name.to_ascii_lowercase();
    crate::game_logic::host_scud_launcher::scud_uses_anthrax_primary(
        &producer.identity.template_name,
    ) || (lower.contains("chem_") && lower.contains("scudstorm"))
}

/// Retail DeliverPayload Payload object for this carpet-bomb faction tier
/// (`CarpetBomb` for the USA/AirF OCLs, `ChinaCarpetBomb` for the China OCL).
pub(crate) fn carpet_bomb_payload_object_for_tier(
    tier: crate::game_logic::special_power_strikes::CarpetBombFactionTier,
) -> &'static str {
    match tier {
        crate::game_logic::special_power_strikes::CarpetBombFactionTier::China => "ChinaCarpetBomb",
        _ => crate::game_logic::special_power_strikes::CARPET_BOMB_PAYLOAD_OBJECT,
    }
}

#[cfg(test)]
mod scud_chem_primary_tests {
    use super::scud_producer_uses_chem_primary;
    use crate::game_logic::{Object, ObjectId, Team, ThingTemplate};
    use std::sync::Arc;

    fn admitted(name: &str, body: &str) -> Object {
        let mut parser = crate::assets::IniParser::new();
        parser
            .parse_ini_content(&format!("Object {name}\n{body}\nEnd\n"), "scud.ini")
            .expect("parse object");
        let mut tmpl = ThingTemplate::new(name);
        tmpl.modules.receiving_object_definition =
            Some(Arc::new(parser.get_definition(name).expect("def").clone()));
        Object::new(tmpl, ObjectId(1), Team::GLA)
    }

    #[test]
    fn scud_chem_primary_uses_authored_side_weapon_or_ocl_not_name() {
        let decoy = admitted(
            "Chem_GLAScudStorm",
            "Side = GLA\nWeaponSet\n  Conditions = None\n  Weapon = PRIMARY ScudStormWeapon\nEnd",
        );
        assert!(!scud_producer_uses_chem_primary(&decoy));

        let by_side = admitted("RenamedStorm", "Side = GLAToxinGeneral");
        assert!(scud_producer_uses_chem_primary(&by_side));

        let by_weapon = admitted(
            "WeaponChemStorm",
            "Side = GLA\nWeaponSet\n  Conditions = None\n  Weapon = PRIMARY Chem_ScudStormWeapon\nEnd",
        );
        assert!(scud_producer_uses_chem_primary(&by_weapon));

        let by_ocl = admitted(
            "OclChemStorm",
            "Side = GLA\nBehavior = OCLSpecialPower StormTag\n  OCL = SUPERWEAPON_AnthraxScudStorm\nEnd",
        );
        assert!(scud_producer_uses_chem_primary(&by_ocl));

        let bare = Object::new(
            ThingTemplate::new("Chem_GLAScudStorm"),
            ObjectId(2),
            Team::GLA,
        );
        assert!(scud_producer_uses_chem_primary(&bare));
    }
}
