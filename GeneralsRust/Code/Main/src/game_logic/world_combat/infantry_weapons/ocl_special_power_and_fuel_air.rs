//! OCL special-power planning/execution, Fuel Air slow-death blasts, and smart-bomb homing.
use generals_game_domain::math::PortableMath as _;
use super::*;

impl GameLogic {
    /// C++ ObjectCreationList::create residual after OCLSpecialPower plan.
    ///
    /// Spawns transport at creation_coord (DeliverPayload) or CreateObject names
    /// at target (SpyDrone). Payload object is tagged at target for drop residual
    /// unless TransportOnly mode (Leaflet/Paradrop host owns impact).
    pub fn execute_ocl_special_power(
        &mut self,
        power_template: &str,
        caster_id: ObjectId,
        target_pos: Vec3,
    ) -> Option<ObjectId> {
        self.execute_ocl_special_power_with_effects(
            power_template,
            caster_id,
            target_pos,
            &mut crate::game_logic::ScriptPresentationEffects::default(),
        )
    }

    pub(crate) fn execute_ocl_special_power_with_effects(
        &mut self,
        power_template: &str,
        caster_id: ObjectId,
        target_pos: Vec3,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> Option<ObjectId> {
        use crate::game_logic::host_ocl_special_power::{
            OclExecuteMode, create_object_for_ocl, deliver_payload_for_ocl,
            ocl_execute_mode_for_template,
        };
        use crate::game_logic::{KindOf, ThingTemplate};

        let plan = self.plan_ocl_special_power(power_template, caster_id, target_pos)?;
        // C++ createOwner=false (USE_OWNER_OBJECT / doSpecialPower): reuse firer.
        if !plan.create_owner {
            self.weapons.warheads.ocl_special_power_reg.record_transport_spawn();
            return Some(caster_id);
        }
        let (team, source_owner_player_id) = {
            let caster = self.objects.get(&caster_id)?;
            let owner_player_id = if caster.owner_player_id.is_some() {
                Some(self.player_owner_for_host_object(caster)?)
            } else {
                None
            };
            (caster.team, owner_player_id)
        };
        let mode = ocl_execute_mode_for_template(power_template);

        if create_object_for_ocl(&plan.ocl_name).is_some()
            || matches!(mode, OclExecuteMode::CreateObject)
        {
            let create = create_object_for_ocl(&plan.ocl_name)?;
            let mut last = None;
            for name in &create.object_names {
                for _ in 0..create.count.max(1) {
                    if !self.definitions.templates.contains_key(name) {
                        let mut tpl = ThingTemplate::new(name);
                        tpl.add_kind_of(KindOf::Vehicle)
                            .add_kind_of(KindOf::Selectable)
                            .set_health(100.0);
                        self.definitions.templates.insert(name.clone(), tpl);
                    }
                    if let Some(id) = self.create_object_for_owner_or_team_with_effects(
                        name,
                        team,
                        source_owner_player_id,
                        plan.target_coord,
                        None,
                        presentation_effects,
                    ) {
                        if let Some(o) = self.objects.get_mut(&id) {
                            o.work.producer_id = Some(caster_id);
                            // C++ ObjectCreationList.cpp:386-393 setCreator on spawned object.
                            o.bind_special_power_completion_creator(caster_id.0);
                        }

                        self.weapons.warheads.ocl_special_power_reg.record_create_object_spawn();
                        last = Some(id);
                    }
                }
            }
            return last;
        }

        let deliver = deliver_payload_for_ocl(&plan.ocl_name)?;
        if !self.definitions.templates.contains_key(&deliver.transport) {
            let mut tpl = ThingTemplate::new(&deliver.transport);
            tpl.add_kind_of(KindOf::Aircraft)
                .add_kind_of(KindOf::Vehicle)
                .add_kind_of(KindOf::Selectable)
                .set_health(500.0);
            self.definitions.templates.insert(deliver.transport.clone(), tpl);
        }
        let transport_id = self.create_object_for_owner_or_team_with_effects(
            &deliver.transport,
            team,
            source_owner_player_id,
            plan.creation_coord,
            None,
            presentation_effects,
        )?;
        if let Some(t) = self.objects.get_mut(&transport_id) {
            t.work.producer_id = Some(caster_id);
            // C++ ObjectCreationList.cpp:386-393 setCreator on DeliverPayload transport.
            t.bind_special_power_completion_creator(caster_id.0);
            let p = t.get_position();
            let yaw = (plan.target_coord.z - p.z).p_atan2(plan.target_coord.x - p.x);
            t.set_orientation_with_partition_owner(yaw, &mut self.partition_manager);
            if deliver.start_at_preferred_height {
                let mut pos = p;
                pos.y = pos.y.max(120.0);
                let _ = t;
                if !self.set_owned_object_position_with_effects(transport_id, pos, self.timing.frame, presentation_effects) {
                    return None;
                }
            }
        }

        self.weapons.warheads.ocl_special_power_reg.record_transport_spawn();

        if mode == OclExecuteMode::TransportOnly {
            return Some(transport_id);
        }

        // C++ DeliverPayload: payload spawns after approach/door delay, not at fire.
        // Queue SuperweaponOclBomb mission; update_deliver_payloads drops payload.
        if !self.definitions.templates.contains_key(&deliver.payload) {
            let mut tpl = ThingTemplate::new(&deliver.payload);
            let pl = deliver.payload.to_ascii_lowercase();
            if pl.contains("bomb") || pl.contains("moab") || pl.contains("missile") {
                tpl.add_kind_of(KindOf::Projectile);
            } else if pl.contains("infantry") || pl.contains("ranger") {
                tpl.add_kind_of(KindOf::Infantry)
                    .add_kind_of(KindOf::Selectable);
            } else {
                tpl.add_kind_of(KindOf::Vehicle);
            }
            tpl.set_health(100.0);
            self.definitions.templates.insert(deliver.payload.clone(), tpl);
        }
        // Align DeliverPayload drop with host superweapon impact_delay.
        let impact_delay = {
            use crate::game_logic::special_power_strikes::{
                A10_STRIKE_IMPACT_DELAY_FRAMES, DAISY_CUTTER_IMPACT_DELAY_FRAMES,
            };
            let n = power_template.to_ascii_lowercase();
            if n.contains("a10") {
                A10_STRIKE_IMPACT_DELAY_FRAMES
            } else if n.contains("daisy") || n.contains("moab") || n.contains("fuelair") {
                DAISY_CUTTER_IMPACT_DELAY_FRAMES
            } else {
                DAISY_CUTTER_IMPACT_DELAY_FRAMES
            }
        };
        let mission_id = self
            .economy.income.host_deliver_payloads
            .queue_superweapon_ocl_bomb_for_owner(
                caster_id,
                team,
                source_owner_player_id,
                plan.target_coord,
                self.timing.frame,
                deliver.payload.clone(),
                impact_delay,
            );
        // Bind live transport object to cargo flight residual for approach motion.
        if let Some(m) = self.economy.income.host_deliver_payloads.get_mut(mission_id) {
            m.transport_object_id = Some(transport_id);
            m.transport_template = deliver.transport.clone();
        }
        if let Some(flight) = self.economy.income.host_deliver_payloads.cargo_flight_mut(mission_id) {
            flight.transport_template = deliver.transport.clone();
            // Seat CreateAtEdge on leftover/live map rim, not residual 0..500.
            let mut edge = plan.creation_coord;
            if deliver.start_at_preferred_height {
                edge.y = edge.y.max(flight.preferred_height);
            }
            flight.edge_spawn_pos = edge;
            flight.current_pos = edge;
            flight.reapproach_pos = edge;
            let dx = plan.target_coord.x - edge.x;
            let dz = plan.target_coord.z - edge.z;
            let dlen = (dx * dx + dz * dz).sqrt().max(0.001);
            flight.dir_x = dx / dlen;
            flight.dir_z = dz / dlen;
            flight.previous_distance =
                crate::game_logic::host_deliver_payload::horizontal_distance_xz(
                    edge,
                    plan.target_coord,
                );
            let yaw = flight.dir_z.p_atan2(flight.dir_x);
            let _ = flight;
            if !self.set_owned_object_position_with_effects(transport_id, edge, self.timing.frame, presentation_effects) {
                return None;
            }
            if let Some(t) = self.objects.get_mut(&transport_id) {
                t.set_orientation_with_partition_owner(yaw, &mut self.partition_manager);
            }
        }
        Some(transport_id)
    }

    /// C++ `TheTerrainLogic->getExtent()` for OCL CreateAtEdge.
    /// Observe this session at planning time; mapless adapters retain world bounds.
    pub(crate) fn ocl_map_extents(&self) -> (f32, f32, f32, f32) {
        let terrain_owner = self.services.world_services.terrain();
        {
            let terrain = crate::read_or_recover(terrain_owner);
            let ext = terrain.get_extent();
            if ext.hi.x > ext.lo.x && ext.hi.y > ext.lo.y {
                return (ext.lo.x, ext.lo.y, ext.hi.x, ext.hi.y);
            }
        }
        (
            self.battle.bounds.world_min.x,
            self.battle.bounds.world_min.z,
            self.battle.bounds.world_max.x,
            self.battle.bounds.world_max.z,
        )
    }

    pub fn plan_ocl_special_power(
        &mut self,
        power_template: &str,
        caster_id: ObjectId,
        target_pos: Vec3,
    ) -> Option<crate::game_logic::host_ocl_special_power::OclSpecialPowerSpawnPlan> {
        use crate::game_logic::host_ocl_special_power::{
            find_ocl_name, peel_for_special_power, plan_ocl_special_power_at_location,
        };
        let (source_pos, unlocked) = {
            let caster = self.objects.get(&caster_id)?;
            let source_pos = caster.get_position();
            // C++ findOCL uses getControllingPlayer(), not a faction-wide slot.
            let unlocked: Vec<String> = self
                .player_owner_for_host_object(caster)
                .and_then(|pid| self.get_player(pid))
                .map(|p| p.unlocked_sciences.iter().cloned().collect())
                .unwrap_or_default();
            (source_pos, unlocked)
        };
        let used_upgrade = peel_for_special_power(power_template)
            .map(|p| {
                let resolved =
                    find_ocl_name(&p, |s| unlocked.iter().any(|u| u.eq_ignore_ascii_case(s)));
                resolved != p.default_ocl
            })
            .unwrap_or(false);
        let (minx, minz, maxx, maxz) = self.ocl_map_extents();
        let plan = {
            use generals_sim::pathfinding::PathfindCellType;
            let grid = &self.pathfinding_system.grid;
            let is_clear = |pos: Vec3| {
                let cell = grid.world_to_grid(pos);
                matches!(grid.cell_type(cell), PathfindCellType::Clear) && !grid.is_blocked(cell)
            };
            plan_ocl_special_power_at_location(
                power_template,
                source_pos,
                target_pos,
                |s| unlocked.iter().any(|u| u.eq_ignore_ascii_case(s)),
                minx,
                minz,
                maxx,
                maxz,
                Some(&is_clear as &dyn Fn(Vec3) -> bool),
            )
        }?;

        self.weapons.warheads.ocl_special_power_reg.record_plan(&plan, used_upgrade);
        Some(plan)
    }

    pub fn set_smart_bomb_target(&mut self, bomb_id: ObjectId, target: Vec3) -> bool {
        let Some(obj) = self.objects.get_mut(&bomb_id) else {
            return false;
        };
        if obj.set_smart_bomb_target(target) {
            self.weapons.warheads.smart_bomb_target_homing_reg.record_target();
            true
        } else {
            false
        }
    }

    /// C++ SmartBombTargetHomingUpdate::update.
    /// C++ SlowDeathBehavior on FuelAir gas: midpoint flame + final detonation.
    pub fn update_fuel_air_gas_slow_death(&mut self) -> generals_sim::GameLogicResult<()> {
        self.update_fuel_air_gas_slow_death_with_effects(
            &mut crate::game_logic::ScriptPresentationEffects::default(),
        )
    }

    pub(crate) fn update_fuel_air_gas_slow_death_with_effects(
        &mut self,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        use crate::game_logic::combat::DamageType;
        use crate::game_logic::host_fuel_air_gas_slow_death::FuelAirGasTickEvent;

        let ids: Vec<ObjectId> = self
            .objects
            .registered()
            .filter(|(_, o)| o.life.demise.fuel_air_gas_slow_death.is_some() && o.is_alive())
            .map(|(id, _)| *id)
            .collect();

        let mut destroy: Vec<ObjectId> = Vec::new();
        for id in ids {
            let pos = self
                .objects
                .get(&id)
                .map(|o| o.get_position())
                .unwrap_or(Vec3::ZERO);
            let producer = self.objects.get(&id).and_then(|o| o.work.producer_id);
            let team = self
                .objects
                .get(&id)
                .map(|o| o.team)
                .unwrap_or(Team::Neutral);
            let ev = {
                let Some(o) = self.objects.get_mut(&id) else {
                    continue;
                };
                let Some(data) = o.life.demise.fuel_air_gas_slow_death.as_mut() else {
                    continue;
                };
                data.tick(self.timing.frame)
            };
            match ev {
                FuelAirGasTickEvent::None => {}
                FuelAirGasTickEvent::InitialFx => {
                    let _ = self.weapons.combat_particles.spawn(
                        CombatParticleKind::DeathExplosion,
                        pos,
                        self.timing.frame,
                        Some(id),
                        None,
                    );
                }
                FuelAirGasTickEvent::MidpointFlame {
                    damage,
                    radius,
                    weapon: _,
                } => {
                    self.weapons.warheads.fuel_air_gas_reg.record_midpoint();
                    let _ = self.apply_fuel_air_radius_damage_with_effects(
                        id,
                        producer,
                        team,
                        pos,
                        damage,
                        radius,
                        DamageType::Flame,
                        presentation_effects,
                    )?;
                }
                FuelAirGasTickEvent::FinalDetonation {
                    damage,
                    radius,
                    weapon: _,
                    fx: _,
                } => {
                    self.weapons.warheads.fuel_air_gas_reg.record_final();
                    let _ = self.apply_fuel_air_radius_damage_with_effects(
                        id,
                        producer,
                        team,
                        pos,
                        damage,
                        radius,
                        DamageType::Explosive,
                        presentation_effects,
                    )?;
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
        }
        for id in destroy {
            self.weapons.warheads.fuel_air_gas_reg.record_destroy();
            // SlowDeathBehavior.cpp448-449: FINAL completes with direct
            // destruction, never a second authored Object::onDie admission.
            let _ = self.destroy_object_with_effects(id, presentation_effects);
        }
        Ok(())
    }

    /// Applies radius damage; returns (attempted damage, direct objects hit,
    /// objects destroyed) so live DeliverPayload flights can credit the
    /// queued special-power strike (C++ Weapon::damageArea stats).
    #[cfg(test)]
    pub(crate) fn apply_fuel_air_radius_damage(
        &mut self,
        source_id: ObjectId,
        producer: Option<ObjectId>,
        _source_team: Team,
        epicenter: Vec3,
        damage: f32,
        radius: f32,
        damage_type: crate::game_logic::combat::DamageType,
    ) -> generals_sim::GameLogicResult<(f32, u32, u32)> {
        self.apply_fuel_air_radius_damage_with_effects(
            source_id,
            producer,
            _source_team,
            epicenter,
            damage,
            radius,
            damage_type,
            &mut crate::game_logic::ScriptPresentationEffects::default(),
        )
    }

    pub(crate) fn apply_fuel_air_radius_damage_with_effects(
        &mut self,
        source_id: ObjectId,
        producer: Option<ObjectId>,
        _source_team: Team,
        epicenter: Vec3,
        damage: f32,
        radius: f32,
        damage_type: crate::game_logic::combat::DamageType,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<(f32, u32, u32)> {
        self.apply_radius_damage_from_source_with_effects(
            source_id,
            producer.or(Some(source_id)),
            epicenter,
            damage,
            radius,
            damage_type,
            presentation_effects,
        )
    }

    /// Weapon damage provenance is independent of the actor excluded from its
    /// own blast. DeliverPayload's visible missile has no launcher ID; unlike
    /// normal launched projectiles its damage source must remain absent.
    pub(crate) fn apply_radius_damage_from_source_with_effects(
        &mut self,
        source_id: ObjectId,
        killer: Option<ObjectId>,
        epicenter: Vec3,
        damage: f32,
        radius: f32,
        damage_type: crate::game_logic::combat::DamageType,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<(f32, u32, u32)> {
        let r2 = radius * radius;
        let mut victims: Vec<_> = self
            .objects
            .registered()
            .filter(|(oid, o)| {
                **oid != source_id && o.is_alive()
                    // Template-only delivery actors have their own impact
                    // callbacks and are excluded from other payloads' splash.
                    && !o.effects.payload.a10_strike_missile
                    && !o.effects.payload.carpet_bomb_payload
                    && !o.effects.payload.artillery_barrage_shell
                    && {
                    let p = o.get_position();
                    let dx = p.x - epicenter.x;
                    let dz = p.z - epicenter.z;
                    dx * dx + dz * dz <= r2
                }
            })
            .map(|(id, _)| (*id, damage))
            .collect();
        self.prepare_radial_impact(
            epicenter, radius, damage_type, damage, source_id,
            victims.iter_mut().map(|(id, amount)| (*id, amount)), presentation_effects,
        );
        let mut total_damage = 0.0_f32;
        let mut objects_hit = 0_u32;
        let mut destroyed = 0_u32;
        for (vid, damage) in victims {
            // Weapon.cpp:1470 completes this victim's callbacks and onDie
            // before visiting the next frozen candidate. Keep objects installed.
            let offset = self.objects.get(&vid).map_or(Vec3::ZERO, |o| o.get_position() - epicenter);
            let Some(result) = self.apply_owned_damage_with_effects(
                vid,
                damage,
                killer,
                damage_type,
                crate::game_logic::host_usa_pilot::HostDeathType::from_host_damage_type(
                    damage_type,
                ),
                None,
                &crate::game_logic::object::DamageHitContext::default().with_blast_offset(offset, radius),
                presentation_effects,
            )? else {
                continue;
            };
            total_damage += damage;
            objects_hit += 1;
            // Direct-hit statistics preserve repairable husk/second-life policy;
            // linked callbacks and armor clipping do not inflate these counts.
            destroyed += u32::from(result.destroyed);
        }
        Ok((total_damage, objects_hit, destroyed))
    }

    #[cfg(test)]
    pub(in super::super::super) fn update_smart_bomb_target_homing(&mut self) {
        self.update_smart_bomb_target_homing_with_effects(&mut Default::default());
    }

    pub(in super::super::super) fn update_smart_bomb_target_homing_with_effects(
        &mut self,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) {
        use crate::game_logic::host_smart_bomb_target_homing::SMART_BOMB_SIGNIFICANTLY_ABOVE_TERRAIN;
        let ids: Vec<ObjectId> = self
            .objects
            .registered()
            .filter(|(_, o)| o.is_alive() && o.aircraft.flights.smart_bomb_target_homing.is_some())
            .map(|(id, _)| *id)
            .collect();
        for id in ids {
            let (pos, hat) = {
                let Some(obj) = self.objects.get(&id) else {
                    continue;
                };
                let pos = obj.get_position();
                let terrain_y = self.terrain_height_at(pos).unwrap_or(0.0);
                (pos, pos.y - terrain_y)
            };
            let Some(obj) = self.objects.get_mut(&id) else {
                continue;
            };
            let Some(h) = obj.aircraft.flights.smart_bomb_target_homing.as_ref() else {
                continue;
            };
            if let Some(np) = h.tick(pos, hat.max(0.0)) {
                // Only apply when clearly above threshold (tick already gates).
                if hat >= SMART_BOMB_SIGNIFICANTLY_ABOVE_TERRAIN {
                    let _ = obj;
                    if !self.set_owned_object_position_with_effects(id, np, self.timing.frame, presentation_effects) {
                        continue;
                    }
                    self.weapons.warheads.smart_bomb_target_homing_reg.record_steer();
                }
            }
        }
    }
}
