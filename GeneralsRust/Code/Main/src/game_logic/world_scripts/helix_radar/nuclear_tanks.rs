impl GameLogic {
    // -----------------------------------------------------------------------
    // China Nuclear Tanks (death blast + radiation + speed)
    // Fail-closed: not full FireWeaponWhenDead exclusive / Nuclear*Locomotor matrix.
    // -----------------------------------------------------------------------

    /// Host Nuclear Tanks residual registry.
    pub fn nuclear_tanks(
        &self,
    ) -> &crate::game_logic::host_nuclear_tanks::HostNuclearTanksRegistry {
        &self.weapons.bombs.nuclear_tanks
    }

    pub(crate) fn apply_nuclear_tanks_death_detonation_at_with_effects(
        &mut self,
        tank_id: ObjectId,
        tank_team: Team,
        tank_pos: Vec3,
        nuke_general: bool,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<bool> {
        use crate::game_logic::host_nuclear_tanks::{
            NUCLEAR_TANK_DAMAGE_TYPE, NUCLEAR_TANK_DEATH_AUDIO, NUCLEAR_TANK_DEATH_TYPE,
            SMALL_RADIATION_AUDIO, is_legal_nuclear_death_target, nuclear_tank_death_damage_at,
            nuclear_tank_death_splash_radius,
        };

        let max_radius = nuclear_tank_death_splash_radius(nuke_general);
        let mut blast_hits = 0u32;
        let mut destroy_ids: Vec<(ObjectId, Team)> = Vec::new();
        let victim_ids: Vec<ObjectId> = self.objects.registered_keys().copied().collect();
        for vid in victim_ids {
            if vid == tank_id {
                continue;
            }
            let Some(victim) = self.objects.get(&vid) else {
                continue;
            };
            let combat_kind = victim.is_kind_of(KindOf::Attackable)
                || victim.is_kind_of(KindOf::Structure)
                || victim.is_kind_of(KindOf::Infantry)
                || victim.is_kind_of(KindOf::Vehicle)
                || victim.is_kind_of(KindOf::Aircraft);
            if !is_legal_nuclear_death_target(
                victim.is_alive(),
                false,
                victim.status.under_construction,
                combat_kind,
            ) {
                continue;
            }
            let vpos = victim.get_position();
            let dist = {
                let dx = vpos.x - tank_pos.x;
                let dz = vpos.z - tank_pos.z;
                (dx * dx + dz * dz).sqrt()
            };
            if dist > max_radius {
                continue;
            }
            let dmg = nuclear_tank_death_damage_at(dist, nuke_general);
            if dmg <= 0.0 {
                continue;
            }
            if let Some(victim) = self.objects.get_mut(&vid) {
                blast_hits = blast_hits.saturating_add(1);
                if {
                    let owned_victim_id = victim.id;
                    let owned_damage_type =
                        crate::game_logic::armor::damage_type_from_legacy_name(
                            NUCLEAR_TANK_DAMAGE_TYPE,
                        );
                    self.apply_settled_damage_owned_with_effects(
                        owned_victim_id,
                        dmg,
                        Some(tank_id),
                        owned_damage_type,
                        crate::game_logic::armor::death_type_from_legacy_name(
                            NUCLEAR_TANK_DEATH_TYPE,
                        ),
                        None,
                        effects,
                    )?
                } {
                    destroy_ids.push((vid, tank_team));
                }
            }
        }

        self.weapons.bombs.nuclear_tanks
            .record_death_detonation(blast_hits, nuke_general);
        let _ = self
            .weapons.bombs.nuclear_tanks
            .spawn_radiation_zone(tank_id, tank_team, tank_pos, self.timing.frame);

        self.queue_audio_event(
            AudioEventRequest::new(NUCLEAR_TANK_DEATH_AUDIO)
                .with_object(tank_id)
                .with_position(tank_pos)
                .with_priority(190),
        );
        self.queue_audio_event(
            AudioEventRequest::new(SMALL_RADIATION_AUDIO)
                .with_position(tank_pos)
                .with_priority(140),
        );
        self.prepare_radial_impact(
            tank_pos, max_radius, crate::game_logic::armor::damage_type_from_legacy_name(NUCLEAR_TANK_DAMAGE_TYPE),
            nuclear_tank_death_damage_at(0., nuke_general), tank_id, std::iter::empty(), effects,
        );
        let fx = if nuke_general { "Nuke_WeaponFX_NapalmMissileDetonation" } else { "WeaponFX_NapalmMissileDetonation" };
        let _ = self.dispatch_fx_list_at_host_position_with_effects(fx, tank_pos, effects);
        let _ = self.weapons.combat_particles.spawn(
            CombatParticleKind::WeaponImpact,
            tank_pos,
            self.timing.frame,
            Some(tank_id),
            None,
        );

        for (vid, killer) in destroy_ids {
            let _ = self.mark_object_for_destruction_with_effects(vid, Some(killer), effects);
        }
        Ok(true)
    }

    #[cfg(test)]
    /// Advance Nuclear Tanks SmallRadiationField residual zones.
    pub(in super::super) fn update_nuclear_tanks_radiation_zones(&mut self) -> generals_sim::GameLogicResult<()> {
        self.update_nuclear_tanks_radiation_zones_with_effects(&mut Default::default())
    }

    pub(in super::super) fn update_nuclear_tanks_radiation_zones_with_effects(
        &mut self,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        if self.weapons.bombs.nuclear_tanks.active_zones().is_empty() {
            return Ok(());
        }
        {
            use crate::game_logic::host_nuclear_tanks::{
                SMALL_RADIATION_FIELD_MAX_HEALTH, SMALL_RADIATION_FIELD_OBJECT,
            };
            use crate::game_logic::world_objects::contamination_field_objects::ContaminationFieldObjectKind;

            let pending: Vec<(u32, ObjectId, Team, Vec3, u32)> = self
                .weapons.bombs.nuclear_tanks
                .active_zones()
                .iter()
                .filter(|zone| zone.object_id.is_none())
                .map(|zone| {
                    (
                        zone.id,
                        zone.source_object,
                        zone.source_team,
                        zone.position,
                        zone.expires_frame,
                    )
                })
                .collect();
            for (zone_id, source, team, position, expires_frame) in pending {
                if let Some(object_id) = self.spawn_contamination_field_object_with_effects(
                    ContaminationFieldObjectKind::Radiation,
                    SMALL_RADIATION_FIELD_OBJECT,
                    team,
                    position,
                    source,
                    expires_frame,
                    SMALL_RADIATION_FIELD_MAX_HEALTH,
                    effects,
                ) {
                    self.weapons.bombs.nuclear_tanks
                        .bind_radiation_object(zone_id, object_id);
                }
            }
        }
        let object_positions: Vec<(ObjectId, Vec3, Team, bool, f32, f32, bool)> = self
            .objects
            .registered()
            .map(|(id, obj)| {
                (
                    *id,
                    obj.get_position(),
                    obj.team,
                    obj.is_alive(),
                    obj.geometry_info().center_height(),
                    obj.geometry_info().bounding_sphere_radius(),
                    obj.is_significantly_above_terrain(),
                )
            })
            .collect();
        let plans = self
            .weapons.bombs.nuclear_tanks
            .plan_due_ticks_with_geometry(self.timing.frame, &object_positions);
        let frame = self.timing.frame;

        for mut plan in plans {
            if self.rules.motion_rules.enhanced() {
                // The dose in the ground does the harm from here on.
                use crate::game_logic::host_nuclear_tanks::{SMALL_RADIATION_DAMAGE, SMALL_RADIATION_RADIUS};
                let at = self.weapons.bombs.nuclear_tanks.active_zones().iter().find(|z| z.id == plan.zone_id).map(|z| z.position);
                if let Some(at) = at {
                    self.surface_impact(at, SMALL_RADIATION_RADIUS, crate::game_logic::combat::DamageType::Radiation, SMALL_RADIATION_DAMAGE, false,
                        crate::game_logic::landscape::claim(plan.source_object, plan.source_team));
                }
                plan.hits.clear();
            }
            let mut total_damage = 0.0_f32;
            let mut applications = 0_u32;
            let mut destroyed = 0_u32;
            for hit in &plan.hits {
                let Some(killed) = self.apply_owned_radiation_field_tick(
                    hit.target_id,
                    hit.damage,
                    plan.source_object,
                    plan.source_team,
                    effects,
                )? else {
                    continue;
                };
                total_damage += hit.damage;
                applications += 1;
                destroyed += u32::from(killed);
            }

            self.weapons.bombs.nuclear_tanks.record_tick_complete(
                plan.zone_id,
                total_damage,
                applications,
                destroyed,
                frame,
            );
        }

        self.weapons.bombs.nuclear_tanks.prune_expired(frame);
        Ok(())
    }
}
