//! SCUD area/poison zones (test-only), Nuke Cannon radiation zones, and Quad Cannon barrel tiers.
use super::*;

impl GameLogic {
    #[cfg(test)]
    pub fn apply_scud_area_at(
        &mut self,
        impact: Vec3,
        source: Option<ObjectId>,
        source_team: Team,
        toxin_warhead: bool,
    ) -> generals_sim::GameLogicResult<(u32, bool)> {
        self.apply_scud_area_at_with_effects(
            impact,
            source,
            source_team,
            toxin_warhead,
            &mut crate::game_logic::ScriptPresentationEffects::default(),
        )
    }

    #[cfg(test)]
    pub(crate) fn apply_scud_area_at_with_effects(
        &mut self,
        impact: Vec3,
        source: Option<ObjectId>,
        source_team: Team,
        toxin_warhead: bool,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<(u32, bool)> {
        use crate::game_logic::host_scud_launcher::{
            SCUD_DAMAGE_TYPE, SCUD_DEATH_TYPE, SCUD_FIRE_AUDIO, SCUD_POISON_AUDIO,
            SCUD_POISON_DAMAGE_TYPE, SCUD_POISON_DEATH_TYPE, UPGRADE_GLA_ANTHRAX_BETA,
            is_legal_scud_splash_target, scud_explosive_damage_at, scud_splash_radius,
            scud_toxin_blast_damage_at,
        };

        let impact_xz = (impact.x, impact.z);
        let max_r = scud_splash_radius(toxin_warhead);
        let mut hits = 0u32;
        let mut any_destroyed = false;
        let mut destroy_ids: Vec<(ObjectId, Option<Team>)> = Vec::new();

        let candidates: Vec<(ObjectId, f32)> = self
            .objects
            .registered()
            .filter_map(|(id, obj)| {
                if source == Some(*id) {
                    return None;
                }
                let combat_kind = obj.is_kind_of(KindOf::Attackable)
                    || obj.is_kind_of(KindOf::Structure)
                    || obj.is_kind_of(KindOf::Infantry)
                    || obj.is_kind_of(KindOf::Vehicle)
                    || obj.is_kind_of(KindOf::Aircraft);
                if !is_legal_scud_splash_target(
                    obj.is_alive(),
                    false,
                    obj.status.under_construction,
                    combat_kind,
                ) {
                    return None;
                }
                let pos = obj.get_position();
                let dist = {
                    let dx = impact_xz.0 - pos.x;
                    let dz = impact_xz.1 - pos.z;
                    (dx * dx + dz * dz).sqrt()
                };
                if dist <= max_r {
                    Some((*id, dist))
                } else {
                    None
                }
            })
            .collect();

        for (id, dist) in candidates {
            let dmg = if toxin_warhead {
                scud_toxin_blast_damage_at(dist)
            } else {
                scud_explosive_damage_at(dist)
            };
            if dmg <= 0.0 {
                continue;
            }
            if let Some(obj) = self.objects.get_mut(&id) {
                let (dt_name, death_name) = if toxin_warhead {
                    (SCUD_POISON_DAMAGE_TYPE, SCUD_POISON_DEATH_TYPE)
                } else {
                    (SCUD_DAMAGE_TYPE, SCUD_DEATH_TYPE)
                };
                let receiving_damage_target_id = obj.id;
                let destroyed = self.apply_residual_damage_owned_with_effects(
                    receiving_damage_target_id,
                    dmg,
                    source,
                    crate::game_logic::armor::damage_type_from_legacy_name(
                        dt_name,
                    ),
                    crate::game_logic::armor::death_type_from_legacy_name(
                        death_name,
                    ),
                    None,
                    presentation_effects,
                )?;
                hits = hits.saturating_add(1);
                if destroyed {
                    any_destroyed = true;
                    destroy_ids.push((id, Some(source_team)));
                }
            }
        }

        for (id, killer) in destroy_ids {
            let _ = self.mark_object_for_destruction_with_effects(id, killer, presentation_effects);
        }

        self.scud_poison_zones.record_area_blast(hits);

        // Toxin / Anthrax residual: spawn MediumPoisonField DoT (Beta/Gamma tier).
        if toxin_warhead {
            use crate::game_logic::host_toxin_tractor::{
                AnthraxResidualTier, UPGRADE_GLA_ANTHRAX_GAMMA, UPGRADE_GLA_ANTHRAX_GAMMA_ALT,
                anthrax_tier_from_flags, is_chem_general_template,
            };
            let anthrax = source
                .and_then(|sid| {
                    self.objects.get(&sid).map(|a| {
                        let has_gamma = a.has_upgrade_tag(UPGRADE_GLA_ANTHRAX_GAMMA)
                            || a.has_upgrade_tag(UPGRADE_GLA_ANTHRAX_GAMMA_ALT)
                            || a.has_upgrade_tag("Chem_Upgrade_GLAAnthraxGamma")
                            || a.has_upgrade_tag("Upgrade_GLAAnthraxGamma");
                        let has_beta = a.has_upgrade_tag(UPGRADE_GLA_ANTHRAX_BETA)
                            || a.has_upgrade_tag("Upgrade_GLAAnthraxBeta");
                        anthrax_tier_from_flags(
                            has_gamma,
                            has_beta,
                            a.plays(crate::game_logic::Role::ToxinGeneral),
                        )
                    })
                })
                .unwrap_or(AnthraxResidualTier::None);
            let source_id = source.unwrap_or(ObjectId(0));
            let _ = self.scud_poison_zones.spawn_zone(
                source_id,
                source_team,
                impact,
                self.frame,
                anthrax,
            );
            self.queue_audio_event(
                AudioEventRequest::new(SCUD_POISON_AUDIO)
                    .with_position(impact)
                    .with_priority(140),
            );
        }

        self.queue_audio_event(
            AudioEventRequest::new(SCUD_FIRE_AUDIO)
                .with_position(impact)
                .with_priority(160),
        );
        // C++ Weapon.cpp FireFX is fire-time only (shared dispatch owns the muzzle);
        // impact uses ProjectileDetonateFX, never a muzzle flash.

        Ok((hits, any_destroyed))
    }

    /// Apply residual multi-barrel salvage tier to a Quad Cannon (crate upgrade residual).
    ///
    /// Fail-closed: not full SalvageCrate collate / W3D turret subobject swap.
    pub fn apply_quad_cannon_barrel_tier(
        &mut self,
        object_id: ObjectId,
        tier: crate::game_logic::host_quad_cannon::QuadCannonBarrelTier,
    ) -> bool {
        use crate::game_logic::host_quad_cannon::{
            delay_frames_to_reload_secs, quad_air_stats,
            quad_ground_stats, quad_weapon_names_for_tier,
        };

        let catalog = self.weapon_definitions.as_ref();
        let Some(obj) = self.objects.get_mut(&object_id) else {
            return false;
        };
        if !obj.authors_quad_cannon_gun() {
            return false;
        }

        let (g_name, a_name) = quad_weapon_names_for_tier(tier);
        let (g_dmg, g_range, g_delay) = quad_ground_stats(tier);
        let (a_dmg, a_range, a_delay) = quad_air_stats(tier);

        // Use the admitted weapon definitions when the world has them.
        let ground = catalog.and_then(|catalog| catalog.instantiate(g_name)).unwrap_or_else(|| {
            let mut w = crate::game_logic::Weapon::default();
            w.damage = g_dmg;
            w.range = g_range;
            w.reload_time = delay_frames_to_reload_secs(g_delay);
            w.can_target_air = false;
            w.can_target_ground = true;
            w.projectile_speed = 0.0;
            w
        });
        let mut air = catalog.and_then(|catalog| catalog.instantiate(a_name)).unwrap_or_else(|| {
            let mut w = crate::game_logic::Weapon::default();
            w.damage = a_dmg;
            w.range = a_range;
            w.reload_time = delay_frames_to_reload_secs(a_delay);
            w.can_target_air = true;
            w.can_target_ground = false;
            w.projectile_speed = 0.0;
            w
        });
        // Ensure AA residual flags even if store template lacked anti mask.
        air.can_target_air = true;
        air.can_target_ground = false;

        // C++ replaces the concrete PRIMARY Weapon when a salvage tier
        // applies.  Its mutable barrel cursor belongs to that instance, not
        // to the template-name slot, so do not carry a partially consumed
        // cursor into the residual replacement.
        let _ = obj.replace_weapon_set_slot(0, Some(ground));
        let _ = obj.replace_weapon_set_slot(1, Some(air));
        true
    }

    #[cfg(test)]
    pub(in super::super::super) fn update_scud_poison_zones(&mut self) -> generals_sim::GameLogicResult<()> {
        self.update_scud_poison_zones_with_effects(
            &mut crate::game_logic::ScriptPresentationEffects::default(),
        )
    }

    #[cfg(test)]
    pub(in super::super::super) fn update_scud_poison_zones_with_effects(
        &mut self,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        let object_positions: Vec<(ObjectId, Vec3, Team, bool, bool)> = self
            .objects
            .registered()
            .map(|(id, obj)| {
                (
                    *id,
                    obj.get_position(),
                    obj.team,
                    obj.is_alive(),
                    obj.is_kind_of(KindOf::Aircraft) || obj.status.airborne_target,
                )
            })
            .collect();

        let plans = self
            .scud_poison_zones
            .plan_due_ticks(self.frame, &object_positions);
        let frame = self.frame;

        for plan in plans {
            let mut total_damage = 0.0_f32;
            let mut applications = 0_u32;
            let mut destroyed = 0_u32;
            let mut destroy_ids: Vec<(ObjectId, Team)> = Vec::new();

            for hit in &plan.hits {
                if let Some(target) = self.objects.get_mut(&hit.target_id) {
                    if !target.is_alive() {
                        continue;
                    }
                    let receiving_damage_target_id = target.id;
                    let killed = self.apply_residual_damage_owned_with_effects(
                        receiving_damage_target_id,
                        hit.damage,
                        Some(plan.source_object),
                        crate::game_logic::host_poisoned_behavior::poison_weapon_damage_type(),
                        plan.death_type,
                        None,
                        presentation_effects,
                    )?;
                    total_damage += hit.damage;
                    applications += 1;
                    if killed {
                        destroyed += 1;
                        destroy_ids.push((hit.target_id, plan.source_team));
                    }
                }
            }

            for (id, killer_team) in destroy_ids {
                let _ = self.mark_object_for_destruction_with_effects(
                    id,
                    Some(killer_team),
                    presentation_effects,
                );
            }

            self.scud_poison_zones.record_tick_complete(
                plan.zone_id,
                total_damage,
                applications,
                destroyed,
                frame,
            );
        }

        self.scud_poison_zones.prune_expired(frame);
        Ok(())
    }

    /// Advance Nuke Cannon MediumRadiationField residual zones.
    #[cfg(test)]
    pub(in super::super::super) fn update_nuke_cannon_radiation_zones(&mut self) -> generals_sim::GameLogicResult<()> {
        self.update_nuke_cannon_radiation_zones_with_effects(
            &mut crate::game_logic::ScriptPresentationEffects::default(),
        )
    }

    pub(in super::super::super) fn update_nuke_cannon_radiation_zones_with_effects(
        &mut self,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        {
            use crate::game_logic::host_nuke_cannon::{
                MEDIUM_RADIATION_FIELD_MAX_HEALTH, MEDIUM_RADIATION_FIELD_OBJECT,
            };
            use crate::game_logic::world_objects::contamination_field_objects::ContaminationFieldObjectKind;

            let pending: Vec<(u32, ObjectId, Team, Vec3, u32)> = self
                .nuke_cannon_residual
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
                    MEDIUM_RADIATION_FIELD_OBJECT,
                    team,
                    position,
                    source,
                    expires_frame,
                    MEDIUM_RADIATION_FIELD_MAX_HEALTH,
                    presentation_effects,
                ) {
                    self.nuke_cannon_residual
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
            .nuke_cannon_residual
            .plan_due_ticks_with_geometry(self.frame, &object_positions);
        let frame = self.frame;

        for mut plan in plans {
            if self.motion_rules.enhanced() {
                // The dose in the ground does the harm from here on.
                use crate::game_logic::host_nuke_cannon::{MEDIUM_RADIATION_DAMAGE_PER_TICK, MEDIUM_RADIATION_RADIUS};
                let at = self.nuke_cannon_residual.active_zones().iter().find(|z| z.id == plan.zone_id).map(|z| z.position);
                if let Some(at) = at {
                    self.surface_impact(at, MEDIUM_RADIATION_RADIUS, crate::game_logic::combat::DamageType::Radiation, MEDIUM_RADIATION_DAMAGE_PER_TICK, false,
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
                    presentation_effects,
                )? else {
                    continue;
                };
                total_damage += hit.damage;
                applications += 1;
                destroyed += u32::from(killed);
            }

            self.nuke_cannon_residual.record_tick_complete(
                plan.zone_id,
                total_damage,
                applications,
                destroyed,
                frame,
            );
        }

        self.nuke_cannon_residual.prune_expired(frame);
        Ok(())
    }
}
