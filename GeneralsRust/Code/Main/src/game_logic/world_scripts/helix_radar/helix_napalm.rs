impl GameLogic {
    // -----------------------------------------------------------------------
    // China Helix NapalmBomb special ability
    // Fail-closed: not full SpecialObject fall / Firestorm expand animation.
    // -----------------------------------------------------------------------

    /// Host Helix Napalm residual registry.
    /// C++ HistoricBonus → FirestormSmallCreationWeapon residual drain.
    pub(in super::super) fn drain_historic_bonus_firestorms(&mut self) {
        let pending = self.weapons.combat_system.take_historic_bonus_firestorms();
        for p in pending {
            // Reuse Helix firestorm DoT residual zones (same OCL FirestormSmall numbers).
            let _ = self.weapons.bombs.helix_napalm.record_drop_and_spawn_firestorm(
                p.source_id,
                p.source_team,
                p.position,
                self.timing.frame,
                p.black_napalm,
                0,
                0.0,
            );
        }
    }

    pub fn helix_napalm(&self) -> &crate::game_logic::host_helix_napalm::HostHelixNapalmRegistry {
        &self.weapons.bombs.helix_napalm
    }

    pub(crate) fn spawn_helix_napalm_bomb_projectile_with_effects(
        &mut self,
        source_id: ObjectId,
        from: glam::Vec3,
        aim: glam::Vec3,
        black_napalm: bool,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> Option<ObjectId> {
        use crate::game_logic::host_height_die::HostHeightDieData;
        use crate::game_logic::host_helix_napalm::{
            NAPALM_BOMB_FALL_SPEED_PER_FRAME, NAPALM_BOMB_HEIGHT_DIE_TARGET,
            NAPALM_BOMB_MAX_HEALTH, NAPALM_BOMB_PROJECTILE,
        };
        use crate::game_logic::{KindOf, ThingTemplate};

        let tpl_name = if black_napalm {
            "BlackNapalmBomb"
        } else {
            NAPALM_BOMB_PROJECTILE
        };
        if !self.definitions.templates.contains_key(tpl_name) {
            let mut t = ThingTemplate::new(tpl_name);
            t.add_kind_of(KindOf::Projectile)
                .set_health(NAPALM_BOMB_MAX_HEALTH)
                .set_cost(0, 0);
            self.definitions.templates.insert(tpl_name.to_string(), t);
        }
        // Also seed NapalmBomb name for height_die peel when black uses alias.
        if black_napalm && !self.definitions.templates.contains_key(NAPALM_BOMB_PROJECTILE) {
            let mut t = ThingTemplate::new(NAPALM_BOMB_PROJECTILE);
            t.add_kind_of(KindOf::Projectile)
                .set_health(NAPALM_BOMB_MAX_HEALTH)
                .set_cost(0, 0);
            self.definitions.templates.insert(NAPALM_BOMB_PROJECTILE.to_string(), t);
        }
        let team = self
            .objects
            .get(&source_id)
            .map(|o| o.team)
            .unwrap_or(Team::Neutral);
        let source_owner_player_id = {
            let source = self.objects.get(&source_id)?;
            if source.owner_player_id.is_some() {
                Some(self.player_owner_for_host_object(source)?)
            } else {
                None
            }
        };
        // Drop slightly below the Helix so freefall residual is visible.
        let mut start = from;
        if start.y < aim.y + 20.0 {
            start.y = aim.y + 40.0;
        }
        // Bias XZ toward aim so the bomb lands near the intended drop point.
        let dir_xz = glam::Vec3::new(aim.x - start.x, 0.0, aim.z - start.z);
        let horiz = dir_xz.length();
        if horiz > 1.0 {
            start += dir_xz * (8.0 / horiz).min(1.0);
        }
        let pid = self.create_object_for_owner_or_team_with_effects(
            tpl_name,
            team,
            source_owner_player_id,
            start,
            None,
            effects,
        )?;
        if let Some(o) = self.objects.get_mut(&pid) {
            o.effects.payload.helix_napalm_bomb_projectile = true;
            o.note_producer(source_id);
            o.active_body_ledger.health.maximum = NAPALM_BOMB_MAX_HEALTH;
            Self::write_object_health_authority_aware(
                o,
                NAPALM_BOMB_MAX_HEALTH,
                &mut self.feedback.health_events,
            );
            // Fall velocity (Y-up).
            let fall_frames = ((start.y - aim.y).max(1.0) / NAPALM_BOMB_FALL_SPEED_PER_FRAME)
                .ceil()
                .max(1.0);
            let vx = (aim.x - start.x) / fall_frames;
            let vz = (aim.z - start.z) / fall_frames;
            o.set_velocity_per_tick(glam::Vec3::new(vx, -NAPALM_BOMB_FALL_SPEED_PER_FRAME, vz));
            if o.life.native_lifecycle.is_none() {
                o.life.demise.height_die = Some(HostHeightDieData::with_target(
                    NAPALM_BOMB_HEIGHT_DIE_TARGET,
                    true,
                    self.timing.frame,
                ));
            }
            o.ensure_height_die(self.timing.frame);
        }
        self.weapons.bombs.helix_napalm.record_projectile_spawn();
        Some(pid)
    }

    #[cfg(test)]
    pub fn update_helix_napalm_bomb_projectiles(&mut self) {
        self.update_helix_napalm_bomb_projectiles_with_effects(&mut Default::default());
    }
    pub fn update_helix_napalm_bomb_projectiles_with_effects(
        &mut self,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) {
        let tree_move_frame = self.timing.frame;
        let flying: Vec<ObjectId> = self
            .objects
            .registered()
            .filter_map(|(id, o)| {
                if o.effects.payload.helix_napalm_bomb_projectile && o.is_alive() {
                    Some(*id)
                } else {
                    None
                }
            })
            .collect();
        for id in flying {
            if let Some(o) = self.objects.get_mut(&id) {
                let p = o.get_position();
                let v = o.velocity_per_tick();
                let _ = o;
                self.set_owned_object_position_with_effects(id, p + v, tree_move_frame, effects);
            }
        }
    }

    #[cfg(test)]
    pub fn activate_helix_napalm_bomb(
        &mut self,
        source_object: ObjectId,
        target_position: Vec3,
    ) -> generals_sim::GameLogicResult<Option<u32>> {
        self.activate_helix_napalm_bomb_with_effects(
            source_object,
            target_position,
            &mut Default::default(),
        )
    }

    pub(crate) fn activate_helix_napalm_bomb_with_effects(
        &mut self,
        source_object: ObjectId,
        target_position: Vec3,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<Option<u32>> {
        use crate::game_logic::host_helix_napalm::{
            HELIX_FIRESTORM_AUDIO, HELIX_NAPALM_DROP_AUDIO, UPGRADE_CHINA_BLACK_NAPALM,
            UPGRADE_HELIX_NAPALM_BOMB, helix_napalm_unlocked, is_helix_napalm_caster,
        };

        let (source_team, template_name, black_napalm, unlocked) = {
            let Some(obj) = self.objects.get(&source_object) else {
                return Ok(None);
            };
            if !obj.is_alive() {
                return Ok(None);
            }
            if !is_helix_napalm_caster(&obj.identity.template_name) {
                return Ok(None);
            }
            let has_upgrade = obj.has_upgrade_tag(UPGRADE_HELIX_NAPALM_BOMB)
                || obj.has_upgrade_tag("Upgrade_HelixNapalmBomb")
                || obj
                    .has_upgrade_tag(crate::game_logic::host_helix_napalm::UPGRADE_HELIX_NUKE_BOMB)
                || obj.has_upgrade_tag("Nuke_Upgrade_HelixNukeBomb")
                || obj.has_upgrade_tag("Upgrade_HelixNukeBomb");
            let unlocked = helix_napalm_unlocked(&obj.identity.template_name, has_upgrade);
            if !unlocked {
                return Ok(None);
            }
            let black = obj.has_upgrade_tag(UPGRADE_CHINA_BLACK_NAPALM)
                || obj.has_upgrade_tag("Upgrade_ChinaBlackNapalm");
            (obj.team, obj.identity.template_name.clone(), black, unlocked)
        };
        let _ = (template_name, unlocked);

        // C++ SpecialObject NapalmBomb fall (HeightDie → FireWeaponWhenDead + OCL firestorm).
        let from = self
            .objects
            .get(&source_object)
            .map(|o| o.get_position())
            .unwrap_or(target_position);
        let bomb_id = self.spawn_helix_napalm_bomb_projectile_with_effects(
            source_object,
            from,
            target_position,
            black_napalm,
            effects,
        );

        // Fail-closed fallback: if projectile spawn fails, keep instant blast residual.
        let (blast_hits, blast_damage) = if bomb_id.is_none() {
            use crate::game_logic::host_helix_napalm::{
                HELIX_NAPALM_SECONDARY_RADIUS, helix_napalm_blast_damage_at,
            };
            let mut blast_hits = 0u32;
            let mut blast_damage = 0.0f32;
            let mut destroy_ids: Vec<(ObjectId, Team)> = Vec::new();
            let victim_ids: Vec<ObjectId> = self.objects.registered_keys().copied().collect();
            for vid in victim_ids {
                if vid == source_object {
                    continue;
                }
                let Some(victim) = self.objects.get(&vid) else {
                    continue;
                };
                if !victim.is_alive() {
                    continue;
                }
                let vpos = victim.get_position();
                let dist = {
                    let dx = vpos.x - target_position.x;
                    let dz = vpos.z - target_position.z;
                    (dx * dx + dz * dz).sqrt()
                };
                if dist > HELIX_NAPALM_SECONDARY_RADIUS {
                    continue;
                }
                let dmg = helix_napalm_blast_damage_at(dist);
                if dmg <= 0.0 {
                    continue;
                }
                if let Some(victim) = self.objects.get_mut(&vid) {
                    blast_damage += dmg.min(victim.active_body_ledger.health.current.max(0.0));
                    blast_hits = blast_hits.saturating_add(1);
                    let res = {
                        let owned_victim_id = victim.id;
                        let owned_damage_type =
                            crate::game_logic::armor::damage_type_from_legacy_name(
                                crate::game_logic::host_helix_napalm::HELIX_NAPALM_DAMAGE_TYPE,
                            );
                        self.apply_settled_damage_owned_with_effects(
                            owned_victim_id,
                            dmg,
                            Some(source_object),
                            owned_damage_type,
                            crate::game_logic::armor::death_type_from_legacy_name(
                                crate::game_logic::host_helix_napalm::HELIX_NAPALM_DEATH_TYPE,
                            ),
                            None,
                            effects,
                        )?
                    };
                    if res {
                        destroy_ids.push((vid, source_team));
                    }
                }
            }
            for (vid, killer) in destroy_ids {
                let _ = self.mark_object_for_destruction_with_effects(vid, Some(killer), effects);
            }
            (blast_hits, blast_damage)
        } else {
            (0, 0.0)
        };

        let zone_id = self.weapons.bombs.helix_napalm.record_drop_and_spawn_firestorm(
            source_object,
            source_team,
            target_position,
            self.timing.frame,
            black_napalm,
            blast_hits,
            blast_damage,
        );
        let _ = bomb_id;

        self.queue_audio_event(
            AudioEventRequest::new(HELIX_NAPALM_DROP_AUDIO)
                .with_object(source_object)
                .with_position(target_position)
                .with_priority(170),
        );
        self.queue_audio_event(
            AudioEventRequest::new(HELIX_FIRESTORM_AUDIO)
                .with_object(source_object)
                .with_position(target_position)
                .with_priority(140),
        );
        self.prepare_radial_impact(
            target_position, 60.,
            crate::game_logic::armor::damage_type_from_legacy_name(crate::game_logic::host_helix_napalm::HELIX_NAPALM_DAMAGE_TYPE),
            400., source_object, std::iter::empty(), effects,
        );
        let _ = self.dispatch_fx_list_at_host_position_with_effects("WeaponFX_BlackNapalmExplosion", target_position, effects);
        let _ = self.weapons.combat_particles.spawn(
            CombatParticleKind::WeaponImpact,
            target_position,
            self.timing.frame,
            Some(source_object),
            None,
        );

        Ok(Some(zone_id))
    }

    #[cfg(test)]
    /// Advance Helix Napalm FirestormSmall residual zones.
    pub(in super::super) fn update_helix_napalm_firestorms(&mut self) -> generals_sim::GameLogicResult<()> {
        self.update_helix_napalm_firestorms_with_effects(&mut Default::default())
    }

    pub(in super::super) fn update_helix_napalm_firestorms_with_effects(
        &mut self,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        let frame = self.timing.frame;
        self.update_helix_firestorm_visuals(effects);
        // Geometry and emitter radii advance every frame. The ordered object
        // snapshot is needed only on a damage scan (FirestormDynamicGeometryInfoUpdate.cpp:221).
        let zones = &self.weapons.bombs.helix_napalm;
        let plans = if zones.active_zones().iter().any(|zone| zone.is_due_tick(frame)) {
            let positions: Vec<_> = self.objects.registered()
                .map(|(id, obj)| (*id, obj.get_position(), obj.team, obj.is_alive()))
                .collect();
            zones.plan_due_ticks(frame, &positions)
        } else {
            Vec::new()
        };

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
                    let killed = {
                        let owned_victim_id = target.id;
                        let owned_damage_type = crate::game_logic::combat::DamageType::Flame;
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

            if plan.place_scorch
                && let Some(zone) = self
                    .weapons
                    .bombs
                    .helix_napalm
                    .active_zones()
                    .iter()
                    .find(|z| z.id == plan.zone_id)
            {
                let pos = zone.position;
                let _ = self.weapons.combat_particles.spawn(
                    CombatParticleKind::DeathExplosion,
                    pos,
                    frame,
                    Some(plan.source_object),
                    None,
                );
            }

            self.weapons.bombs.helix_napalm.record_tick_complete(
                plan.zone_id,
                total_damage,
                applications,
                destroyed,
                frame,
            );
        }

        #[cfg(feature = "game_client")]
        for zone in self.weapons.bombs.helix_napalm.active_zones() {
            if zone.is_expired(frame) {
                self.weapons.bombs.firestorm_particles.forget(zone.id);
            }
        }
        self.weapons.bombs.helix_napalm.prune_expired(frame);
        Ok(())
    }
}
