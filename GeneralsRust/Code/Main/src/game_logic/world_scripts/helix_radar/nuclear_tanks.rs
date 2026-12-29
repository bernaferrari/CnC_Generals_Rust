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
                let res = {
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
                }; if res {
                    destroy_ids.push((vid, tank_team));
                }
            }
        }

        self.weapons
            .bombs
            .nuclear_tanks
            .record_death_detonation(blast_hits, nuke_general);
        let _ = self.weapons.bombs.nuclear_tanks.spawn_radiation_zone(
            tank_id,
            tank_team,
            tank_pos,
            self.timing.frame,
        );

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
        use crate::game_logic::world_objects::contamination_field_objects::RadiationField;
        self.update_radiation_fields(RadiationField::Small, effects)
    }
}
