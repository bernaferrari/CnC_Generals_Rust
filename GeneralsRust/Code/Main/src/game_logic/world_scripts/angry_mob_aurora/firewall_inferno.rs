//! China FireWall/Firestorm and Inferno Cannon fire-zone residual methods.
use super::*;

impl GameLogic {
    // -----------------------------------------------------------------------
    // China FireWall / Firestorm residual (Dragon Tank FIRE_WEAPON secondary)
    // Fail-closed: not full OCL FireWallSegment / InchForwardLocomotor / projectile stream.
    // -----------------------------------------------------------------------

    /// Host FireWall registry.
    pub fn fire_walls(&self) -> &crate::game_logic::host_firewall::HostFireWallRegistry {
        &self.fire_walls
    }

    #[cfg(test)]
    /// Activate China FireWall residual: line of fire damage zones from caster
    /// toward `target_position` (retail DragonTankFireWallWeapon → OCL_FireWallSegment).
    ///
    /// Fail-closed: not full projectile stream / InchForwardLocomotor crawl /
    /// BlackNapalm upgraded segments / weapon-slot AI matrix.
    pub fn activate_firewall(
        &mut self,
        source_object: ObjectId,
        target_position: Vec3,
    ) -> Option<u32> {
        self.activate_firewall_with_effects(source_object, target_position, &mut Default::default())
    }

    pub(crate) fn activate_firewall_with_effects(
        &mut self,
        source_object: ObjectId,
        target_position: Vec3,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> Option<u32> {
        use crate::game_logic::host_dragon_tank::has_black_napalm_upgrade;
        use crate::game_logic::host_firewall::{FIREWALL_ACTIVATE_AUDIO, FIREWALL_BURN_AUDIO};

        let (caster_pos, source_team, upgraded) = {
            let obj = self.objects.lookup(&source_object)?;
            if !obj.is_alive() {
                return None;
            }
            (
                obj.get_position(),
                obj.team,
                has_black_napalm_upgrade(&obj.applied_upgrades),
            )
        };

        let frame = self.frame;
        let id = self.fire_walls.activate(
            source_object,
            source_team,
            caster_pos,
            target_position,
            frame,
            upgraded,
        );
        if upgraded {
            #[cfg(test)] {
            self.dragon_tank_residual_black_napalm_upgrades = self
                .dragon_tank_residual_black_napalm_upgrades
                .saturating_add(1);
            }
        }

        self.queue_audio_event(
            AudioEventRequest::new(FIREWALL_ACTIVATE_AUDIO)
                .with_object(source_object)
                .with_position(caster_pos)
                .with_priority(160),
        );
        self.queue_audio_event(
            AudioEventRequest::new(FIREWALL_BURN_AUDIO)
                .with_object(source_object)
                .with_position(target_position)
                .with_priority(140),
        );

        // Residual flame particle at first segment (presentation observability).
        if let Some(wall) = self.fire_walls.active_walls().iter().find(|w| w.id == id) {
            if let Some(seg) = wall.segments.first() {
                let _ = self.combat_particles.spawn(
                    CombatParticleKind::WeaponMuzzleFlash,
                    seg.position,
                    frame,
                    Some(source_object),
                    None,
                );
            }
        }

        // C++ OCL_FireWallSegment CreateObject residual along wall line.
        let _ = self.spawn_firewall_segment_objects_with_effects(
            id,
            source_object,
            source_team,
            effects,
        );

        Some(id)
    }

    /// Resolve the retail damage source for a wall victim. FireWallSegment
    /// objects fire their own weapons; the caster is producer/owner lineage,
    /// not the DamageInfo source. Legacy saves or failed spawns keep the older
    /// caster fallback.
    fn firewall_segment_damage_source(&self, wall_id: u32, target_pos: Vec3) -> Option<ObjectId> {
        self.objects
            .registered()
            .filter(|(_, segment)| {
                segment.area_effect.firewall_segment
                    && !segment.status.destroyed
                    && segment.area_effect.firewall_segment_wall_id == Some(wall_id)
            })
            .filter_map(|(id, segment)| {
                let pos = segment.get_position();
                let dx = target_pos.x - pos.x;
                let dz = target_pos.z - pos.z;
                let distance_squared = dx * dx + dz * dz;
                (distance_squared
                    <= crate::game_logic::host_firewall::FIREWALL_SEGMENT_RADIUS
                        * crate::game_logic::host_firewall::FIREWALL_SEGMENT_RADIUS)
                    .then_some((distance_squared, *id))
            })
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, id)| id)
    }

    /// Resolve the FireFieldSmall object that owns this zone's weapon damage.
    fn inferno_fire_field_damage_source(&self, zone_id: u32) -> Option<ObjectId> {
        self.objects.registered().find_map(|(id, field)| {
            (field.area_effect.inferno_fire_field
                && !field.status.destroyed
                && field.area_effect.inferno_fire_field_zone_id == Some(zone_id))
            .then_some(*id)
        })
    }

    #[cfg(test)]
    /// Advance FireWall residual: apply periodic flame damage along active segments.
    pub(in crate::game_logic) fn update_firewalls(&mut self) -> generals_sim::GameLogicResult<()> {
        self.update_firewalls_with_effects(&mut Default::default())
    }

    pub(in super::super::super) fn update_firewalls_with_effects(
        &mut self,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        let plans = self.fire_walls.plan_due_ticks_with_objects(self.frame, || {
            self.objects
                .registered()
                .map(|(id, obj)| (*id, obj.get_position(), obj.team, obj.is_alive()))
                .collect::<Vec<_>>()
        });
        let frame = self.frame;

        for plan in plans {
            if self.motion_rules.enhanced()
                && let Some((i, wall)) = self.fire_walls.active_walls().iter().enumerate().find(|(_, w)| w.id == plan.wall_id)
            {
                let heat = generals_sim::firewall::HostFireWallRegistry::wall_damage_per_tick(wall.upgraded);
                for index in 0..wall.segments.len() {
                    let segment = &self.fire_walls.active_walls()[i].segments[index];
                    self.heat_surface(segment.position, segment.radius, heat, plan.source_object);
                }
            }
            let mut total_damage = 0.0_f32;
            let mut applications = 0_u32;
            let mut destroyed = 0_u32;
            let mut destroy_ids: Vec<(ObjectId, Team)> = Vec::new();

            for hit in &plan.hits {
                let damage_source = self
                    .objects
                    .get(&hit.target_id)
                    .map(|target| target.get_position())
                    .and_then(|target_pos| self.firewall_segment_damage_source(plan.wall_id, target_pos))
                    .unwrap_or(plan.source_object);
                if let Some(target) = self.objects.get_mut(&hit.target_id) {
                    if !target.is_alive() {
                        continue;
                    }
                    let killed = {
                        let owned_victim_id = target.id;
                        let owned_damage_type = crate::game_logic::combat::DamageType::Flame;
                        self.apply_residual_damage_owned_with_effects(
                            owned_victim_id,
                            hit.damage,
                            Some(damage_source),
                            owned_damage_type,
                            crate::game_logic::host_usa_pilot::HostDeathType::from_host_damage_type(
                                owned_damage_type,
                            ),
                            None,
                            effects,
                        )
                    }?;
                    total_damage += hit.damage;
                    applications += 1;
                    if killed {
                        destroyed += 1;
                        destroy_ids.push((hit.target_id, plan.source_team));
                    }
                }
            }

            for (id, killer_team) in destroy_ids {
                let _ = self.mark_object_for_destruction_with_effects(id, Some(killer_team), effects);
            }

            self.fire_walls.record_tick_complete(
                plan.wall_id,
                total_damage,
                applications,
                destroyed,
                frame,
            );
        }

        self.fire_walls.prune_expired(frame);
        Ok(())
    }

    // -----------------------------------------------------------------------
    // China Inferno Cannon residual (FireFieldSmall DoT on shell impact)
    // Fail-closed: not full InfernoTankShell projectile / OCL_FireFieldSmall object spawn.
    // -----------------------------------------------------------------------

    /// Host Inferno Cannon fire-zone registry.
    pub fn inferno_fire_zones(
        &self,
    ) -> &crate::game_logic::host_inferno_cannon::HostInfernoFireZoneRegistry {
        &self.inferno_fire_zones
    }

    #[cfg(test)]
    pub fn spawn_inferno_fire_zone(
        &mut self,
        source_object: ObjectId,
        source_team: Team,
        impact: Vec3,
        upgraded: bool,
    ) -> u32 {
        self.spawn_inferno_fire_zone_with_effects(
            source_object,
            source_team,
            impact,
            upgraded,
            &mut Default::default(),
        )
    }

    #[cfg(test)]
    pub(crate) fn spawn_inferno_fire_zone_with_effects(
        &mut self,
        source_object: ObjectId,
        source_team: Team,
        impact: Vec3,
        upgraded: bool,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> u32 {
        use crate::game_logic::host_inferno_cannon::{
            INFERNO_CANNON_FIRE_AUDIO, INFERNO_FIRE_BURN_AUDIO,
        };

        let frame = self.frame;
        let id =
            self.inferno_fire_zones
                .spawn_zone(source_object, source_team, impact, frame, upgraded);

        self.queue_audio_event(
            AudioEventRequest::new(INFERNO_CANNON_FIRE_AUDIO)
                .with_object(source_object)
                .with_position(impact)
                .with_priority(160),
        );
        self.queue_audio_event(
            AudioEventRequest::new(INFERNO_FIRE_BURN_AUDIO)
                .with_object(source_object)
                .with_position(impact)
                .with_priority(140),
        );

        // No shooter muzzle at impact (C++ FireFX is fire-time
        // only; impact presentation is OCL_FireFieldSmall below).

        // OCL_FireFieldSmall / FireFieldUpgradedSmall object residual.
        let _ = self.spawn_inferno_fire_field_object_with_effects(
            id,
            impact,
            upgraded,
            source_team,
            Some(source_object),
            effects,
        );

        id
    }

    #[cfg(test)]
    /// C++ OCL_FireFieldSmall CreateObject FireFieldSmall residual.
    pub fn spawn_inferno_fire_field_object(
        &mut self,
        zone_id: u32,
        impact: Vec3,
        upgraded: bool,
        team: Team,
    ) -> Option<ObjectId> {
        self.spawn_inferno_fire_field_object_with_effects(
            zone_id,
            impact,
            upgraded,
            team,
            None,
            &mut Default::default(),
        )
    }

    #[cfg(test)]
    pub(crate) fn spawn_inferno_fire_field_object_with_effects(
        &mut self,
        zone_id: u32,
        impact: Vec3,
        upgraded: bool,
        team: Team,
        source_object: Option<ObjectId>,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> Option<ObjectId> {
        use crate::game_logic::host_inferno_cannon::{
            INFERNO_FIRE_DURATION_FRAMES, INFERNO_FIRE_FIELD_MAX_HEALTH,
            INFERNO_FIRE_FIELD_TEMPLATE, INFERNO_FIRE_FIELD_TEMPLATE_UPGRADED,
        };
        use crate::game_logic::{KindOf, ThingTemplate};

        let name = if upgraded {
            INFERNO_FIRE_FIELD_TEMPLATE_UPGRADED
        } else {
            INFERNO_FIRE_FIELD_TEMPLATE
        };
        if !self.templates.contains_key(name) {
            let mut t = ThingTemplate::new(name);
            t.add_kind_of(KindOf::Immobile)
                .set_health(INFERNO_FIRE_FIELD_MAX_HEALTH)
                .set_cost(0, 0);
            self.templates.insert(name.to_string(), t);
        }
        let mut pos = impact;
        pos.y = 0.0; // ON_GROUND_ALIGNED residual
        // ObjectCreationList.cpp:917 attaches the spawning source as producer;
        // preserve its live controller on the field object. Damage itself is
        // still sourced by this FireField object, matching the owning weapon
        // update rather than the launcher.
        let source_owner_player_id = source_object.and_then(|source| {
            self.objects
                .get(&source)
                .and_then(|object| self.player_owner_for_host_object(object))
        });
        let pid = self.create_object_for_owner_or_team_with_effects(
            name,
            team,
            source_owner_player_id,
            pos,
            None,
            effects,
        )?;
        let expires = self
            .frame
            .saturating_add(INFERNO_FIRE_DURATION_FRAMES.max(1));
        if let Some(o) = self.objects.get_mut(&pid) {
            if let Some(source_object) = source_object {
                o.note_producer(source_object);
            }
            o.area_effect.inferno_fire_field = true;
            o.area_effect.inferno_fire_field_upgraded = upgraded;
            o.area_effect.inferno_fire_field_expires_frame = Some(expires);
            o.area_effect.inferno_fire_field_zone_id = Some(zone_id);
            // Native body semantics come from this receiving definition. The
            // bootstrap substitute has no authored body to initialize it.
            if o.thing().template.body_kind.is_none() {
                o.health.current = INFERNO_FIRE_FIELD_MAX_HEALTH;
                o.health.maximum = INFERNO_FIRE_FIELD_MAX_HEALTH;
                o.uses_inactive_body = true;
                o.status.effectively_dead = true;
            }
        }
        self.inferno_fire_zones.record_fire_field_object(1);
        Some(pid)
    }

    #[cfg(test)]
    /// Advance Inferno fire zones: apply periodic flame damage in residual radius.
    pub(in super::super::super) fn update_inferno_fire_zones(&mut self) -> generals_sim::GameLogicResult<()> {
        self.update_inferno_fire_zones_with_effects(&mut Default::default())
    }

    pub(in super::super::super) fn update_inferno_fire_zones_with_effects(
        &mut self,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        let plans = self.inferno_fire_zones.plan_due_ticks_with_objects(self.frame, || {
            self.objects
                .registered()
                .map(|(id, obj)| (*id, obj.get_position(), obj.team, obj.is_alive()))
                .collect::<Vec<_>>()
        });
        let frame = self.frame;

        for plan in plans {
            if self.motion_rules.enhanced()
                && let Some(zone) = self.inferno_fire_zones.active_zones().iter().find(|z| z.id == plan.zone_id)
            {
                self.heat_surface(zone.position, zone.radius, zone.damage_per_tick, plan.source_object);
            }
            let mut total_damage = 0.0_f32;
            let mut applications = 0_u32;
            let mut destroyed = 0_u32;
            let mut destroy_ids: Vec<(ObjectId, Team)> = Vec::new();

            for hit in &plan.hits {
                let damage_source = self
                    .inferno_fire_field_damage_source(plan.zone_id)
                    .unwrap_or(plan.source_object);
                if let Some(target) = self.objects.get_mut(&hit.target_id) {
                    if !target.is_alive() {
                        continue;
                    }
                    let killed = {
                        let owned_victim_id = target.id;
                        let owned_damage_type = crate::game_logic::combat::DamageType::Flame;
                        self.apply_residual_damage_owned_with_effects(
                            owned_victim_id,
                            hit.damage,
                            Some(damage_source),
                            owned_damage_type,
                            crate::game_logic::host_usa_pilot::HostDeathType::from_host_damage_type(
                                owned_damage_type,
                            ),
                            None,
                            effects,
                        )
                    }?;
                    total_damage += hit.damage;
                    applications += 1;
                    if killed {
                        destroyed += 1;
                        destroy_ids.push((hit.target_id, plan.source_team));
                    }
                }
            }

            for (id, killer_team) in destroy_ids {
                let _ = self.mark_object_for_destruction_with_effects(id, Some(killer_team), effects);
            }

            self.inferno_fire_zones.record_tick_complete(
                plan.zone_id,
                total_damage,
                applications,
                destroyed,
                frame,
            );
        }

        self.inferno_fire_zones.prune_expired(frame);
        Ok(())
    }
}
