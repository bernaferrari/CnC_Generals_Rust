//! America Aurora dive bomb and FuelAir gas object residual methods.
use generals_game_domain::math::PortableMath as _;
use super::*;

impl GameLogic {
    // -----------------------------------------------------------------------
    // America Aurora dive bomb (delayed FuelAir / AuroraBomb area damage)
    // Fail-closed: not full AuroraBombLocomotor / HeightDieUpdate / gas OCL path.
    // -----------------------------------------------------------------------

    /// Host Aurora dive-bomb residual registry.
    pub fn aurora_bombs(&self) -> &crate::game_logic::host_aurora_bomb::HostAuroraBombRegistry {
        &self.weapons.bombs.aurora_bombs
    }

    #[cfg(test)]
    pub(crate) fn spawn_aurora_bomb_projectile_with_effects(
        &mut self,
        mission_id: u32,
        source_id: ObjectId,
        source_owner_player_id: Option<u32>,
        from: glam::Vec3,
        aim: glam::Vec3,
        projectile_name: &str,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> Option<ObjectId> {
        use crate::game_logic::host_aurora_bomb::{
            AURORA_BOMB_HEIGHT_DIE_TARGET, AURORA_BOMB_LOCO_MIN_SPEED, AURORA_BOMB_LOCO_SPEED,
            AURORA_BOMB_PROJECTILE, AURORA_BOMB_PROJECTILE_MAX_HEALTH,
        };
        use crate::game_logic::host_height_die::HostHeightDieData;
        use crate::game_logic::{KindOf, ThingTemplate};

        let name = if projectile_name.is_empty() {
            AURORA_BOMB_PROJECTILE
        } else {
            projectile_name
        };
        if !self.definitions.templates.contains_key(name) {
            let mut t = ThingTemplate::new(name);
            t.add_kind_of(KindOf::Projectile)
                .set_health(AURORA_BOMB_PROJECTILE_MAX_HEALTH)
                .set_cost(0, 0);
            self.definitions.templates.insert(name.to_string(), t);
        }
        let team = self
            .objects
            .lookup(&source_id)
            .map(|o| o.team)
            .unwrap_or(Team::Neutral);
        // Drop slightly below the aircraft so freefall/guidance is visible.
        let mut start = from;
        if start.y < aim.y + 30.0 {
            start.y = aim.y + 80.0;
        } else {
            start.y -= 5.0;
        }
        let pid = self.create_object_for_owner_or_team_with_effects(
            name,
            team,
            source_owner_player_id,
            start,
            None,
            effects,
        )?;
        let speed = AURORA_BOMB_LOCO_SPEED;
        let min_speed = AURORA_BOMB_LOCO_MIN_SPEED;
        let to_aim = aim - start;
        let dist = to_aim.length().max(0.001);
        let dir = to_aim / dist;
        let mut vel = dir * speed.max(min_speed);
        // Bias downward (dive bomb).
        vel.y = vel.y.min(-min_speed * 0.35);
        if let Some(o) = self.objects.get_mut(&pid) {
            o.effects.payload.aurora_bomb_projectile = true;
            o.effects.payload.aurora_bomb_aim = Some([aim.x, aim.y, aim.z]);
            o.effects.payload.aurora_bomb_mission_id = Some(mission_id);
            o.note_producer(source_id);
            o.active_body_ledger.health.maximum = AURORA_BOMB_PROJECTILE_MAX_HEALTH;
            Self::write_object_health_authority_aware(
                o,
                AURORA_BOMB_PROJECTILE_MAX_HEALTH,
                &mut self.feedback.health_events,
            );
            o.set_physical_velocity(vel);
            o.set_orientation_with_partition_owner(dir.z.p_atan2(dir.x), &mut self.partition_manager);
            if o.life.native_lifecycle.is_none() {
                o.life.demise.height_die = Some(HostHeightDieData::with_target(
                    AURORA_BOMB_HEIGHT_DIE_TARGET,
                    true,
                    self.timing.frame.saturating_add(1),
                ));
            }
            o.ensure_height_die(self.timing.frame);
        }
        self.weapons.bombs.aurora_bombs.record_projectile_spawn();
        Some(pid)
    }

    #[cfg(test)]
    pub fn update_aurora_bomb_projectiles(&mut self) {
        self.update_aurora_bomb_projectiles_with_effects(&mut Default::default())
    }

    pub(crate) fn update_aurora_bomb_projectiles_with_effects(
        &mut self,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) {
        let tree_move_frame = self.timing.frame;
        use crate::game_logic::host_aurora_bomb::{
            AURORA_BOMB_LOCO_MIN_SPEED, AURORA_BOMB_LOCO_SPEED,
        };
        // Drop shells whose mission already completed residual detonation.
        let mut stale = Vec::new();
        let mut flying = Vec::new();
        for (id, object) in self.objects.registered() {
            if !object.effects.payload.aurora_bomb_projectile || !object.is_alive() {
                continue;
            }
            if object
                .effects.payload.aurora_bomb_mission_id
                .is_some_and(|mission| !self.weapons.bombs.aurora_bombs.has_mission(mission))
            {
                stale.push(*id);
            } else {
                flying.push(*id);
            }
        }
        let removed_stale = !stale.is_empty();
        for id in stale {
            if let Some(o) = self.objects.get_mut(&id) {
                o.effects.payload.aurora_bomb_projectile = false;
                {
                    o.internal_change_health(-o.active_body_ledger.health.current);
                }
                o.status.destroyed = true;
            }
            let team = self.objects.lookup(&id).map(|o| o.team);
            let _ = self.mark_object_for_destruction_with_effects(id, team, effects);
        }
        let speed = AURORA_BOMB_LOCO_SPEED;
        let min_speed = AURORA_BOMB_LOCO_MIN_SPEED;
        if removed_stale {
            // Shell destruction callbacks can change which projectiles fly.
            flying.clear();
            flying.extend(
                self.objects
                    .registered()
                    .filter(|(_, object)| object.effects.payload.aurora_bomb_projectile && object.is_alive())
                    .map(|(id, _)| *id),
            );
        }
        let mut arrived: Vec<ObjectId> = Vec::new();
        for id in flying {
            let (aim, pos) = {
                let Some(o) = self.objects.lookup(&id) else {
                    continue;
                };
                let aim = o
                    .effects.payload.aurora_bomb_aim
                    .map(|a| glam::Vec3::new(a[0], a[1], a[2]))
                    .unwrap_or_else(|| o.get_position());
                (aim, o.get_position())
            };
            let to_aim = aim - pos;
            let dist = to_aim.length();
            let vel = if dist > 0.001 {
                let mut v = to_aim.normalize() * speed.max(min_speed);
                // Keep dive component while high.
                if pos.y > aim.y + 10.0 {
                    v.y = v.y.min(-min_speed * 0.5);
                }
                v
            } else {
                glam::Vec3::new(0.0, -speed, 0.0)
            };
            if let Some(o) = self.objects.get_mut(&id) {
                o.set_physical_velocity(vel);
                let next = pos + o.velocity_per_tick();
                if !self.set_owned_object_position_with_effects(id, next, tree_move_frame, effects) {
                    continue;
                }
                let Some(o) = self.objects.get_mut(&id) else { continue };
                o.set_orientation_with_partition_owner(
                    vel.z.p_atan2(vel.x),
                    &mut self.partition_manager,
                );
            }
            let new_pos = pos + vel;
            let near = glam::Vec3::new(aim.x - new_pos.x, 0.0, aim.z - new_pos.z).length() < 8.0
                && new_pos.y <= aim.y + 12.0;
            let height_die = self
                .objects
                .get_mut(&id)
                .map(|o| o.tick_height_die(self.timing.frame, 0.0))
                .unwrap_or(false);
            if near || height_die {
                arrived.push(id);
            }
        }
        for id in arrived {
            // Snap to aim residual and mark dead; detonation is mission-timer driven.
            if let Some(o) = self.objects.get_mut(&id) {
                if let Some(a) = o.effects.payload.aurora_bomb_aim {
                    let _ = o;
                    if !self.set_owned_object_position_with_effects(
                        id, glam::Vec3::new(a[0], a[1], a[2]), tree_move_frame, effects,
                    ) {
                        continue;
                    }
                }
                let Some(o) = self.objects.get_mut(&id) else { continue };
                {
                    o.internal_change_health(-o.active_body_ledger.health.current);
                }
                o.status.destroyed = true;
                o.status.effectively_dead = true;
                o.effects.payload.aurora_bomb_projectile = false;
            }
            let team = self.objects.lookup(&id).map(|o| o.team);
            let _ = self.mark_object_for_destruction_with_effects(id, team, effects);
        }
    }

    #[cfg(test)]
    pub fn queue_aurora_bomb(
        &mut self,
        kind: crate::game_logic::host_aurora_bomb::HostAuroraBombKind,
        source_object: ObjectId,
        source_team: Team,
        target_position: Vec3,
    ) -> u32 {
        self.queue_aurora_bomb_with_effects(
            kind,
            source_object,
            source_team,
            target_position,
            &mut Default::default(),
        )
    }

    #[cfg(test)]
    pub(crate) fn queue_aurora_bomb_with_effects(
        &mut self,
        kind: crate::game_logic::host_aurora_bomb::HostAuroraBombKind,
        source_object: ObjectId,
        source_team: Team,
        target_position: Vec3,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> u32 {
        use crate::game_logic::host_aurora_bomb::AURORA_BOMB_LAUNCH_AUDIO;

        let frame = self.timing.frame;
        let source_owner_player_id = self
            .objects
            .lookup(&source_object)
            .and_then(|object| self.player_owner_for_host_object(object));
        let id = self.weapons.bombs.aurora_bombs.queue_for_owner(
            kind,
            source_object,
            source_team,
            source_owner_player_id,
            target_position,
            frame,
        );

        // C++ AuroraBomb SpecialObject (guided drop under aircraft).
        let from = self
            .objects
            .lookup(&source_object)
            .map(|o| o.get_position())
            .unwrap_or(target_position);
        let _ = self.spawn_aurora_bomb_projectile_with_effects(
            id,
            source_object,
            source_owner_player_id,
            from,
            target_position,
            kind.projectile_object_name(),
            effects,
        );

        self.queue_audio_event(
            AudioEventRequest::new(kind.activate_audio())
                .with_object(source_object)
                .with_position(target_position)
                .with_priority(170),
        );
        // No launch muzzle here; callers run inside the
        // accepted-shot path where shared dispatch already plays FireFX once.
        let _ = frame;
        let _ = AURORA_BOMB_LAUNCH_AUDIO; // name residual documented via activate_audio
        id
    }

    pub(crate) fn spawn_aurora_fuel_air_gas_object_with_effects(
        &mut self,
        kind: crate::game_logic::host_aurora_bomb::HostAuroraBombKind,
        source_object: ObjectId,
        source_team: Team,
        source_owner_player_id: Option<u32>,
        position: Vec3,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> Option<ObjectId> {
        use crate::game_logic::host_fuel_air_gas_slow_death::FUEL_AIR_GAS_MAX_HEALTH;
        use crate::game_logic::{KindOf, ThingTemplate};

        let gas_name = kind.fuel_air_gas_object_name()?;
        if !self.definitions.templates.contains_key(gas_name) {
            let mut t = ThingTemplate::new(gas_name);
            t.add_kind_of(KindOf::Immobile)
                .set_health(FUEL_AIR_GAS_MAX_HEALTH)
                .set_cost(0, 0);
            self.definitions.templates.insert(gas_name.to_string(), t);
        }
        let place = Vec3::new(position.x, position.y.max(0.0) + 20.0, position.z);
        let gid = self.create_object_for_owner_or_team_with_effects(
            gas_name,
            source_team,
            source_owner_player_id,
            place,
            None,
            effects,
        )?;
        if let Some(o) = self.objects.get_mut(&gid) {
            o.note_producer(source_object);
            o.active_body_ledger.health.maximum = FUEL_AIR_GAS_MAX_HEALTH;
            Self::write_object_health_authority_aware(
                o,
                FUEL_AIR_GAS_MAX_HEALTH,
                &mut self.feedback.health_events,
            );
            o.movement.max_speed = 0.0;
            o.armament.weapon = None;
            o.armament.secondary_weapon = None;
            o.ensure_fuel_air_gas_slow_death(self.timing.frame);
        }
        if self
            .objects
            .lookup(&gid)
            .and_then(|o| o.life.demise.fuel_air_gas_slow_death.as_ref())
            .is_some()
        {
            self.weapons.warheads.fuel_air_gas_reg.record_install();
        }
        #[cfg(test)] { self.observations.combat.aurora_fuel_air_gas_spawned = self.observations.combat.aurora_fuel_air_gas_spawned.saturating_add(1); }
        Some(gid)
    }

    #[cfg(test)]
    pub(in super::super::super) fn update_aurora_bombs(&mut self) -> generals_sim::GameLogicResult<()> {
        self.update_aurora_bombs_with_effects(&mut Default::default())
    }

    pub(in super::super::super) fn update_aurora_bombs_with_effects(
        &mut self,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        self.weapons.bombs.aurora_bombs.clear_frame_events();

        let plans = self.weapons.bombs.aurora_bombs.plan_due_impacts_with_objects(self.timing.frame, || {
            self.objects
                .registered()
                .map(|(id, obj)| (*id, obj.get_position(), obj.team, obj.is_alive()))
                .collect::<Vec<_>>()
        });

        for mut plan in plans {
            // FuelAir: CreateObjectDie gas SpecialObject carries SlowDeath detonation.
            if plan.kind.is_fuel_air() {
                let gas_id = self.spawn_aurora_fuel_air_gas_object_with_effects(
                    plan.kind,
                    plan.source_object,
                    plan.source_team,
                    plan.source_owner_player_id,
                    plan.target_position,
                    effects,
                );
                let _ = self.dispatch_fx_list_at_host_position_with_effects("AirF_FX_AuroraBombExplode", plan.target_position, effects);
                // Impact cue (bomb shell break / ignite path).
                let _ = self.weapons.combat_particles.spawn(
                    CombatParticleKind::DeathExplosion,
                    plan.target_position,
                    self.timing.frame,
                    Some(plan.source_object),
                    None,
                );
                self.queue_audio_event(
                    AudioEventRequest::new(plan.kind.impact_audio())
                        .with_object(plan.source_object)
                        .with_position(plan.target_position)
                        .with_priority(200),
                );
                self.weapons.bombs.aurora_bombs.record_impact_complete(
                    plan.mission_id,
                    0.0,
                    if gas_id.is_some() { 1 } else { 0 },
                    0,
                );
                let _ = gas_id;
                continue;
            }

            // The residual uses its original armor policy, but the physical
            // payload is a bomb. Fuel-air missions detonate later on the gas.
            self.prepare_radial_impact(
                plan.target_position, plan.kind.radius(), crate::game_logic::combat::DamageType::AuroraBomb,
                plan.kind.damage(), plan.source_object,
                plan.hits.iter_mut().map(|hit| (hit.target_id, &mut hit.damage)), effects,
            );
            let mut total_damage = 0.0_f32;
            let mut objects_hit = 0_u32;
            let mut objects_destroyed = 0_u32;
            let mut destroy_ids: Vec<(ObjectId, Team)> = Vec::new();

            for hit in &plan.hits {
                if let Some(target) = self.objects.get_mut(&hit.target_id) {
                    if !target.is_alive() {
                        continue;
                    }
                    // BodyModule last_damage_source residual for cash bounty killer.
                    let destroyed = {
                        let owned_victim_id = target.id;
                        let owned_damage_type = crate::game_logic::combat::DamageType::Unresistable;
                        self.apply_settled_damage_owned_with_effects(
                            owned_victim_id,
                            hit.damage,
                            Some(plan.source_object),
                            owned_damage_type,
                            crate::game_logic::host_usa_pilot::HostDeathType::from_host_damage_type(
                                owned_damage_type,
                            ),
                            None,
                            effects,
                        )
                    }?;
                    total_damage += hit.damage;
                    objects_hit += 1;
                    if destroyed {
                        objects_destroyed += 1;
                        destroy_ids.push((hit.target_id, plan.source_team));
                    }
                }
            }

            for (id, killer_team) in destroy_ids {
                let _ = self.mark_object_for_destruction_with_effects(id, Some(killer_team), effects);
            }

            // AuroraBombWeapon ProjectileDetonationFX.
            let _ = self.dispatch_fx_list_at_host_position_with_effects("FX_AuroraBombDetonate", plan.target_position, effects);
            // Impact feedback: explosion particle + audio at epicenter.
            let _ = self.weapons.combat_particles.spawn(
                CombatParticleKind::DeathExplosion,
                plan.target_position,
                self.timing.frame,
                Some(plan.source_object),
                None,
            );
            self.queue_audio_event(
                AudioEventRequest::new(plan.kind.impact_audio())
                    .with_object(plan.source_object)
                    .with_position(plan.target_position)
                    .with_priority(200),
            );

            self.weapons.bombs.aurora_bombs.record_impact_complete(
                plan.mission_id,
                total_damage,
                objects_hit,
                objects_destroyed,
            );

            log::info!(
                "Host Aurora {} bomb {} completed at {:?} (dmg={:.1}, hit={}, killed={})",
                plan.kind.label(),
                plan.mission_id,
                plan.target_position,
                total_damage,
                objects_hit,
                objects_destroyed
            );
        }
        Ok(())
    }
}
