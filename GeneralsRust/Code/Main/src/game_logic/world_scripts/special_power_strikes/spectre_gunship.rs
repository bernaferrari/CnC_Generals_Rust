//! Spectre Gunship orbit target filtering, ticking, strafe smoke, and howitzer shell objects.
#![allow(unused_imports, non_snake_case)]
use super::*;

impl GameLogic {
    /// C++ `SpectreGunshipUpdate::update` `isEffectivelyDead` / missing-object `cleanUp`.
    /// Live orbit fields are sourced from the command-center caster; resolve the
    /// bound / produced gunship and treat missing or `!is_alive` as shot down.
    fn spectre_orbit_source_gunship_is_dead(&self, source: ObjectId) -> bool {
        if let Some(obj) = self.objects.get(&source) {
            if obj.abilities.powers.spectre_gunship_update.is_some() {
                return !obj.is_alive();
            }
            if let Some(gid) = obj
                .abilities.powers.spectre_gunship_deployment
                .as_ref()
                .and_then(|d| d.gunship_id)
            {
                return self.objects.get(&gid).is_none_or(|g| !g.is_alive());
            }
        }
        let mut saw_gunship = false;
        for obj in self.objects.registered_values() {
            if obj.work.producer_id == Some(source) && obj.abilities.powers.spectre_gunship_update.is_some() {
                saw_gunship = true;
                if obj.is_alive() {
                    return false;
                }
            }
        }
        saw_gunship
    }

    /// Live gunship world position for leftover `is_fair_distance_from_ship`.
    fn spectre_orbit_gunship_position(&self, source: ObjectId) -> Option<Vec3> {
        if let Some(obj) = self.objects.get(&source) {
            if obj.abilities.powers.spectre_gunship_update.is_some() {
                return Some(obj.get_position());
            }
            if let Some(gid) = obj
                .abilities.powers.spectre_gunship_deployment
                .as_ref()
                .and_then(|d| d.gunship_id)
            {
                return self
                    .objects
                    .get(&gid)
                    .filter(|g| g.is_alive())
                    .map(|g| g.get_position());
            }
        }
        self.objects.registered_values().find_map(|obj| {
            (obj.work.producer_id == Some(source)
                && obj.abilities.powers.spectre_gunship_update.is_some()
                && obj.is_alive())
            .then(|| obj.get_position())
        })
    }

    /// The bound / produced gunship OBJECT for a strike source (CC caster or
    /// the ship itself) — mirrors [`Self::spectre_orbit_gunship_position`].
    /// C++ plays HowitzerFire / FireFX on the firing ship's object id.
    fn spectre_orbit_bound_gunship_id(&self, source: ObjectId) -> Option<ObjectId> {
        if let Some(obj) = self.objects.get(&source) {
            if obj.abilities.powers.spectre_gunship_update.is_some() {
                return Some(source);
            }
            if let Some(gid) = obj
                .abilities.powers.spectre_gunship_deployment
                .as_ref()
                .and_then(|d| d.gunship_id)
            {
                if self.objects.get(&gid).is_some_and(|g| g.is_alive()) {
                    return Some(gid);
                }
                return None;
            }
        }
        self.objects
            .registered_values()
            .find(|obj| {
                obj.work.producer_id == Some(source)
                    && obj.abilities.powers.spectre_gunship_update.is_some()
                    && obj.is_alive()
            })
            .map(|obj| obj.id)
    }

    /// C++ `PartitionFilterLiveMapEnemies` / leftover `relationship_to`:
    /// real-team ENEMIES only. Disguise is not applied here — C++ uses
    /// `getRelationship` on the real object, then
    /// `PartitionFilterStealthedAndUndetected` exempts `isDisguisedAsEnemy`.
    /// Missing owner ids fall back to faction (other playable team).
    fn spectre_orbit_relationship_enemies_ids(
        &self,
        source_id: ObjectId,
        source_team: Team,
        target_id: ObjectId,
        target_team: Team,
    ) -> bool {
        let (src_owner, src_inst) = self
            .objects
            .get(&source_id)
            .map(|o| (o.owner_player_id, o.identity.team_instance_name.clone()))
            .unwrap_or((None, String::new()));
        let (tgt_owner, tgt_inst) = self
            .objects
            .get(&target_id)
            .map(|o| (o.owner_player_id, o.identity.team_instance_name.clone()))
            .unwrap_or((None, String::new()));
        self.spectre_orbit_owners_are_enemies(
            src_owner,
            &src_inst,
            source_team,
            tgt_owner,
            &tgt_inst,
            target_team,
        )
    }

    fn spectre_orbit_owners_are_enemies(
        &self,
        src_owner: Option<u32>,
        src_inst: &str,
        source_team: Team,
        tgt_owner: Option<u32>,
        tgt_inst: &str,
        target_team: Team,
    ) -> bool {
        if src_owner.is_some() && tgt_owner.is_some() {
            return Self::object_relationship_from_owners(
                &self.team_factory,
                &self.roster.players,
                src_owner,
                src_inst,
                tgt_owner,
                tgt_inst,
            ) == game_engine::common::game_common::Relationship::Enemies;
        }
        target_team != source_team && target_team != Team::Neutral && source_team != Team::Neutral
    }

    /// Source copied player identity, independent of faction and HashMap iteration.
    fn spectre_orbit_disguised_player_id(&self, target_id: ObjectId) -> Option<u32> {
        self.objects.get(&target_id)?.sensors.disguise.shown_player_id
    }

    /// Leftover `SpectreGunshipUpdate::is_disguised_as_enemy`.
    /// KINDOF_DISGUISER + OBJECT_STATUS_DISGUISED + gunship relationship to
    /// the disguise (apparent) player's default team is ENEMIES.
    fn spectre_orbit_is_disguised_as_enemy(
        &self,
        source_id: ObjectId,
        source_team: Team,
        target_id: ObjectId,
    ) -> bool {
        let Some(target) = self.objects.get(&target_id) else {
            return false;
        };
        if !target.is_kind_of(KindOf::Disguiser) || !target.status.disguised {
            return false;
        }
        let Some(disguise_team) = target.sensors.disguise.shown_team else {
            return false;
        };
        let (src_owner, src_inst) = self
            .objects
            .get(&source_id)
            .map(|o| (o.owner_player_id, o.identity.team_instance_name.clone()))
            .unwrap_or((None, String::new()));
        crate::game_logic::special_power_strikes::spectre_orbit_is_disguised_as_enemy(
            true,
            true,
            self.spectre_orbit_owners_are_enemies(
                src_owner,
                &src_inst,
                source_team,
                self.spectre_orbit_disguised_player_id(target_id),
                "",
                disguise_team,
            ),
        )
    }

    /// C++ `PartitionFilterFreeOfFog`: `getShroudedStatus == OBJECTSHROUD_CLEAR`.
    /// No FOW / no grid / no PartitionData → CLEAR (Object.cpp:1786-1788).
    fn spectre_orbit_fog_clear(&self, viewer_player_id: Option<u32>, target_id: ObjectId) -> bool {
        if !self.rules.match_rules.skirmish_rules.fog_of_war {
            return true;
        }
        let Some(pid) = viewer_player_id else {
            return true;
        };
        let shroud_manager = std::sync::Arc::clone(self.services.world_services.shroud());
        let Ok(mgr) = shroud_manager.lock() else {
            return true;
        };
        if !mgr.has_shroud_grid() {
            return true;
        }
        match mgr.get_host_object_shroud_status(pid, target_id.0) {
            Some(generals_sim::object::ObjectShroudStatus::Clear) => true,
            Some(_) => false,
            None => true,
        }
    }

    /// Live residual of C++ Spectre acquire filters (stealth / fog / neutral / air).
    ///
    /// Stealth gate is leftover `find_target_in_radius`: STEALTHED && !DETECTED
    /// unless `is_disguised_as_enemy`. `is_effectively_stealthed` is wrong —
    /// DISGUISED clears that flag so any disguised Bomb Truck would pass and
    /// then real-team ENEMIES would shoot a friendly-presenting truck.
    fn spectre_orbit_target_allowed_by_id(
        &self,
        source_id: ObjectId,
        source_team: Team,
        source_player_id: Option<u32>,
        target_id: ObjectId,
    ) -> bool {
        let Some((alive, stealthed, detected, is_air, team)) =
            self.objects.get(&target_id).map(|t| {
                (
                    t.is_alive(),
                    t.status.stealthed,
                    t.status.detected,
                    t.is_kind_of(KindOf::Aircraft) || t.status.airborne_target,
                    t.team,
                )
            })
        else {
            return false;
        };
        let stealthed_undetected =
            crate::game_logic::special_power_strikes::spectre_orbit_stealthed_undetected_blocks(
                stealthed,
                detected,
                self.spectre_orbit_is_disguised_as_enemy(source_id, source_team, target_id),
            );
        crate::game_logic::special_power_strikes::spectre_orbit_target_passes_partition_filters(
            alive,
            self.spectre_orbit_relationship_enemies_ids(source_id, source_team, target_id, team),
            stealthed_undetected,
            is_air,
            self.spectre_orbit_fog_clear(source_player_id, target_id),
        )
    }

    #[cfg(test)]
    pub(in super::super::super) fn test_spectre_orbit_target_allowed_by_id(
        &self,
        source_id: ObjectId,
        source_team: Team,
        source_player_id: Option<u32>,
        target_id: ObjectId,
    ) -> bool {
        self.spectre_orbit_target_allowed_by_id(source_id, source_team, source_player_id, target_id)
    }

    #[cfg(test)]
    pub(in super::super::super) fn test_spectre_orbit_relationship_enemies_ids(
        &self,
        source_id: ObjectId,
        source_team: Team,
        target_id: ObjectId,
        target_team: Team,
    ) -> bool {
        self.spectre_orbit_relationship_enemies_ids(source_id, source_team, target_id, target_team)
    }

    fn spectre_orbit_source_viewer(
        &self,
        source_object: ObjectId,
        source_team: Team,
    ) -> Option<u32> {
        self.objects
            .get(&source_object)
            .and_then(|o| o.owner_player_id)
            .or_else(|| self.player_id_for_team(source_team))
    }

    /// Snapshot for `plan_due_orbit_ticks`: drop stealth / fog / neutral / air.
    fn spectre_orbit_filtered_positions(&self) -> Vec<(ObjectId, Vec3, Team, bool)> {
        let sources: Vec<(ObjectId, Team, Option<u32>)> = self
            .special_ops.special_power_strikes
            .orbit_fields()
            .iter()
            .map(|f| {
                (
                    f.source_object,
                    f.source_team,
                    self.spectre_orbit_source_viewer(f.source_object, f.source_team),
                )
            })
            .collect();
        let ids: Vec<ObjectId> = self.objects.registered_keys().copied().collect();
        ids.into_iter()
            .filter_map(|id| {
                let (pos, team, alive) = {
                    let obj = self.objects.get(&id)?;
                    (obj.get_position(), obj.team, obj.is_alive())
                };
                let allowed = if sources.is_empty() {
                    alive
                } else {
                    sources.iter().any(|(sid, steam, pid)| {
                        self.spectre_orbit_target_allowed_by_id(*sid, *steam, *pid, id)
                    })
                };
                allowed.then_some((id, pos, team, alive))
            })
            .collect()
    }

    /// Unfiltered alive non-air snapshot for the howitzer blast victim set.
    ///
    /// C++: the shell's EXPLOSION follows RadiusDamageAffects
    /// ALLIES ENEMIES NEUTRALS — the acquire filters (stealth / fog / team)
    /// gate TARGETING only, they do not shield blast victims. Aircraft are
    /// exempt (SpectreHowitzerGun AntiAirborneVehicle/Infantry = No).
    fn spectre_orbit_blast_positions(&self) -> Vec<(ObjectId, Vec3, Team, bool)> {
        let ids: Vec<ObjectId> = self.objects.registered_keys().copied().collect();
        ids.into_iter()
            .filter_map(|id| {
                let obj = self.objects.get(&id)?;
                let is_air = obj.is_kind_of(KindOf::Aircraft) || obj.status.airborne_target;
                let alive = obj.is_alive();
                (!is_air && alive).then_some((id, obj.get_position(), obj.team, alive))
            })
            .collect()
    }

    #[cfg(test)]
    /// Tick residual Spectre orbit fields spawned at orbit insertion.
    /// Fail-closed vs full SpectreGunshipUpdate gattling-strafe / howitzer projectile.
    pub(in super::super::super) fn update_spectre_orbit_fields(
        &mut self,
    ) -> generals_sim::GameLogicResult<()> {
        self.update_spectre_orbit_fields_with_effects(&mut Default::default())
    }

    pub(in super::super::super) fn update_spectre_orbit_fields_with_effects(
        &mut self,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        use crate::game_logic::special_power_strikes::{
            HostSpectreOrbitDamageStream, SPECTRE_VOICE_RAPID_FIRE_SLOT,
            spectre_voice_rapid_fire_crossings,
        };
        self.apply_pending_special_power_overrides();
        if self.special_ops.special_power_strikes.orbit_fields().is_empty() {
            return Ok(());
        }
        // C++ cease fire on isEffectivelyDead / cleanUp when the gunship is gone.
        // Do this before planning ticks so a dead gunship never lands another volley.
        let frame = self.timing.frame;
        let dead_sources: Vec<ObjectId> = self
            .special_ops.special_power_strikes
            .orbit_fields()
            .iter()
            .map(|f| f.source_object)
            .filter(|&src| self.spectre_orbit_source_gunship_is_dead(src))
            .collect();
        if !dead_sources.is_empty() {
            crate::game_logic::host_spectre_gunship_update::expire_orbit_fields_on_gunship_dead(
                self.special_ops.special_power_strikes.orbit_fields_mut(),
                frame,
                |src| dead_sources.contains(&src),
            );
        }
        // Bind live ship position when a gunship exists. Keep the orbit-ring
        // stand-in when the residual host path has no ship object yet — C++
        // acquire always has getObject(); None here would fail-close gattling
        // on every caster-only orbit field.
        let gunship_pos: Vec<(u32, Option<Vec3>)> = self
            .special_ops.special_power_strikes
            .orbit_fields()
            .iter()
            .map(|f| (f.id, self.spectre_orbit_gunship_position(f.source_object)))
            .collect();
        for (id, pos) in gunship_pos {
            if let Some(pos) = pos {
                if let Some(field) = self
                    .special_ops.special_power_strikes
                    .orbit_fields_mut()
                    .iter_mut()
                    .find(|f| f.id == id)
                {
                    field.gunship_position = Some(pos);
                }
            }
        }
        self.special_ops.special_power_strikes
            .advance_orbit_shoot_at(self.timing.frame);

        let object_positions = self.spectre_orbit_filtered_positions();
        let blast_positions = self.spectre_orbit_blast_positions();

        let plans = self.special_ops.special_power_strikes.plan_due_orbit_ticks(
            self.timing.frame,
            &object_positions,
            &blast_positions,
        );
        let frame = self.timing.frame;

        for plan in plans {
            let mut total_damage = 0.0_f32;
            let mut applications = 0_u32;
            let mut destroyed = 0_u32;
            let mut destroy_ids: Vec<(ObjectId, Team)> = Vec::new();

            for hit in &plan.hits {
                // A shell hurts when it lands, not when it is fired.
                if self.rules.motion_rules.enhanced() && hit.stream == HostSpectreOrbitDamageStream::Howitzer { continue; }
                // Gattling acquire keeps the full C++ filter chain at apply
                // time; the howitzer blast damages everything it planned —
                // friendlies / neutrals / stealthed / fogged included
                // (RadiusDamageAffects ALLIES ENEMIES NEUTRALS).
                if hit.stream == HostSpectreOrbitDamageStream::Gattling {
                    let source_player =
                        self.spectre_orbit_source_viewer(plan.source_object, plan.source_team);
                    if !self.spectre_orbit_target_allowed_by_id(
                        plan.source_object,
                        plan.source_team,
                        source_player,
                        hit.target_id,
                    ) {
                        continue;
                    }
                }
                if let Some(target) = self.objects.get_mut(&hit.target_id) {
                    if !target.is_alive() {
                        continue;
                    }
                    // C++ SpectreHowitzerGun detonation: DamageType EXPLOSION,
                    // DeathType EXPLODED (armor multipliers + death FX routing).
                    // Gattling keeps its immediate residual path.
                    let killed = match hit.stream {
                        HostSpectreOrbitDamageStream::Howitzer => {
                            let owned_victim_id = target.id;
                            let owned_damage_type =
                                crate::game_logic::combat::DamageType::Explosive;
                            self.apply_settled_damage_owned_with_effects(
                                owned_victim_id,
                                hit.damage,
                                Some(plan.source_object),
                                owned_damage_type,
                                crate::game_logic::host_usa_pilot::HostDeathType::Exploded,
                                None,
                                effects,
                            )
                        }
                        HostSpectreOrbitDamageStream::Gattling => {
                            let owned_victim_id = target.id;
                            let owned_damage_type =
                                crate::game_logic::combat::DamageType::Unresistable;
                            self.apply_settled_damage_owned_with_effects(owned_victim_id, hit.damage, Some(plan.source_object), owned_damage_type, crate::game_logic::host_usa_pilot::HostDeathType::from_host_damage_type(owned_damage_type), None, effects)
                        }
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
                self.mark_object_for_destruction_with_effects(id, Some(killer_team), effects)?;
            }

            // C++ AI wide-acquire steer (:530-556): m_positionToShootAt snaps
            // to the acquired position so the gattling wind and howitzer follow
            // both track it. Applied before this tick's advance_orbit_strafe.
            if let Some(acquired) = plan.wide_acquire_position {
                if let Some(field) = self
                    .special_ops.special_power_strikes
                    .orbit_fields_mut()
                    .iter_mut()
                    .find(|f| f.id == plan.field_id)
                {
                    field.position_to_shoot_at = acquired;
                }
            }

            let prev_rapid_cues = self
                .special_ops.special_power_strikes
                .orbit_fields()
                .iter()
                .find(|f| f.id == plan.field_id)
                .map(|f| f.rapid_fire_voice_cues)
                .unwrap_or(0);
            self.special_ops.special_power_strikes.record_orbit_tick_complete(
                plan.field_id,
                total_damage,
                applications,
                destroyed,
                frame,
            );
            // C++ FiringTracker.cpp:251-255 speedUp MEAN→FAST: one
            // getPerUnitSound("VoiceRapidFire") per FAST entry, on the firing
            // unit (object + position) — same dispatch the gattling lanes do.
            let rapid_crossings = self
                .special_ops.special_power_strikes
                .orbit_fields()
                .iter()
                .find(|f| f.id == plan.field_id)
                .map(|f| {
                    spectre_voice_rapid_fire_crossings(prev_rapid_cues, f.rapid_fire_voice_cues)
                })
                .unwrap_or(0);
            for _ in 0..rapid_crossings {
                self.queue_resolved_per_unit_sound(
                    plan.source_object,
                    SPECTRE_VOICE_RAPID_FIRE_SLOT,
                    true,
                    true,
                    None,
                    140,
                );
            }
        }
        self.special_ops.special_power_strikes.advance_orbit_strafe(frame);
        #[cfg(feature = "game_client")]
        self.spawn_spectre_gattling_strafe_smoke(effects);

        self.special_ops.special_power_strikes.prune_expired_orbit(frame);
        Ok(())
    }

    /// C++ `SpectreGunshipUpdate.cpp:598-643` — leftover `createParticleSystem`
    /// at gattling target ±5 / ground height while firing and PARTIAL_CLEAR.
    #[cfg(feature = "game_client")]
    fn spawn_spectre_gattling_strafe_smoke(
        &mut self,
        particle_owner: &mut dyn crate::game_logic::combat_particles::ParticleBindingAccess,
    ) {
        use crate::game_logic::combat_particles::CombatParticleKind;
        use crate::game_logic::host_spectre_gunship_update::{
            spectre_gattling_strafe_smoke_impact, spectre_gunship_visible_for_strafe_fx,
            spectre_orbit_gattling_is_firing,
        };
        use crate::game_logic::special_power_strikes::SPECTRE_GATTLING_STRAFE_FX;

        let frame = self.timing.frame;
        let shots: Vec<(ObjectId, Vec3)> = self
            .special_ops.special_power_strikes
            .orbit_fields()
            .iter()
            .filter(|field| !field.is_expired(frame) && spectre_orbit_gattling_is_firing(field))
            .map(|field| (field.source_object, field.gattling_aim()))
            .collect();

        for (source, aim) in shots {
            let shroud = self.local_player_id().and_then(|pid| {
                std::sync::Arc::clone(self.services.world_services.shroud())
                    .lock()
                    .ok()
                    .and_then(|mgr| mgr.get_host_object_shroud_status(pid, source.0))
            });
            if !spectre_gunship_visible_for_strafe_fx(shroud) {
                continue;
            }
            let terrain = self.services.world_services.terrain();
            let random = &mut self.view.session_view.client_random;
            let impact = spectre_gattling_strafe_smoke_impact(
                aim,
                |x, z| {
                    let terrain = read_or_recover(terrain);
                    Some(terrain.get_ground_height(x, z, None))
                },
                |lo, hi| random.next_real(lo, hi),
            );
            if self.rules.motion_rules.enhanced()
                && let Some(ship) = self.spectre_orbit_bound_gunship_id(source).and_then(|id| self.objects.get(&id))
            {
                let (from, side) = (ship.get_position() - Vec3::Y * 4., ship.owner_player_id);
                self.rain_rounds(side, from, impact, 2.6);
                continue;
            }
            let _ = self.weapons.combat_particles.spawn_named(
                CombatParticleKind::WeaponImpact,
                SPECTRE_GATTLING_STRAFE_FX,
                impact,
                frame,
                Some(source),
                None,
                particle_owner,
            );
        }
    }

    #[cfg(test)]
    /// C++ SpectreHowitzerShell ThingFactory Object (orbit howitzer ticks).
    pub fn spawn_spectre_howitzer_shell_objects_for_new_spawns(&mut self) {
        self.spawn_spectre_howitzer_shell_objects_for_new_spawns_with_effects(
            &mut Default::default(),
        )
    }

    pub(crate) fn spawn_spectre_howitzer_shell_objects_for_new_spawns_with_effects(
        &mut self,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) {
        use crate::game_logic::combat_particles::CombatParticleKind;
        use crate::game_logic::special_power_strikes::{
            SPECTRE_HOWITZER_FIRE_FX, SPECTRE_HOWITZER_HEIGHT_DIE_INITIAL_DELAY_FRAMES,
            SPECTRE_HOWITZER_SHELL_MAX_HEALTH, SPECTRE_HOWITZER_SHELL_MAX_LIFESPAN_FRAMES,
            SPECTRE_HOWITZER_SHELL_OBJECT, SPECTRE_HOWITZER_SHELL_SCALE,
        };
        use crate::game_logic::{KindOf, ThingTemplate};

        let pending = self
            .special_ops.special_power_strikes
            .take_howitzer_shell_spawns_this_frame();
        if pending.is_empty() {
            return;
        }
        if !self.definitions.templates.contains_key(SPECTRE_HOWITZER_SHELL_OBJECT) {
            let mut t = ThingTemplate::new(SPECTRE_HOWITZER_SHELL_OBJECT);
            t.add_kind_of(KindOf::Projectile)
                .set_health(SPECTRE_HOWITZER_SHELL_MAX_HEALTH)
                .set_cost(0, 0);
            // Retail WeaponObjects.ini Scale = 0.6 on the shell drawable.
            t.asset_scale = SPECTRE_HOWITZER_SHELL_SCALE;
            self.definitions.templates
                .insert(SPECTRE_HOWITZER_SHELL_OBJECT.to_string(), t);
        }
        // C++ DumbProjectileBehavior DEFAULT_MAX_LIFESPAN (10 s → 300f): the
        // shell detonates at end of life even without a HeightDie impact
        // (DumbProjectileBehavior.cpp:39-44, 561-565). HeightDie InitialDelay
        // (30f) only arms the pad-safe ground kill.
        let expires = self
            .timing.frame
            .saturating_add(SPECTRE_HOWITZER_SHELL_MAX_LIFESPAN_FRAMES);
        let frame = self.timing.frame;
        for (source, team, pos) in pending {
            let gunship_id = self
                .spectre_orbit_bound_gunship_id(source)
                .unwrap_or(source);
            let gunship_pos = self
                .objects
                .get(&gunship_id)
                .map(|o| o.get_position())
                .unwrap_or(pos);
            // C++ SpectreGunshipUpdate.cpp:585-586 — per-unit
            // getPerUnitSound("HowitzerFire") + setObjectID on the gunship,
            // per shot. No fallback when the slot is unauthored.
            self.queue_resolved_per_unit_sound(gunship_id, "HowitzerFire", true, true, None, 150);
            // C++ Weapon.cpp:897-941 — FireFX WeaponFX_GenericTankGunNoTracer
            // plays at the gunship on every shot.
            let _ = self.weapons.combat_particles.spawn_named(
                CombatParticleKind::WeaponMuzzleFlash,
                SPECTRE_HOWITZER_FIRE_FX,
                gunship_pos,
                frame,
                Some(gunship_id),
                None,
                effects,
            );
            if self.rules.motion_rules.enhanced() {
                // Rounds are drawn at 1000 units a second. The shell keeps their pace.
                let side = self.objects.get(&gunship_id).and_then(|o| o.owner_player_id);
                self.rain_rounds(side, gunship_pos - Vec3::Y * 5., pos, 4.6);
                let ticks = (gunship_pos.distance(pos) * 0.03).ceil() as u32;
                self.weapons.gunnery.falling.push((frame + ticks, source, pos));
                continue;
            }
            if let Some(oid) = self.create_object_with_script_effects(
                SPECTRE_HOWITZER_SHELL_OBJECT,
                team,
                pos,
                None,
                effects,
            ) {
                if let Some(o) = self.objects.get_mut(&oid) {
                    o.effects.payload.spectre_howitzer_shell = true;
                    o.note_producer(source);
                    o.effects.payload.spectre_howitzer_shell_expires_frame = Some(expires);
                    o.active_body_ledger.health.maximum = SPECTRE_HOWITZER_SHELL_MAX_HEALTH;
                    Self::write_object_health_authority_aware(
                        o,
                        SPECTRE_HOWITZER_SHELL_MAX_HEALTH,
                        &mut self.feedback.health_events,
                    );
                    // Fall residual toward ground.
                    o.set_velocity_per_tick(Vec3::new(0.0, -14.0, 0.0));
                }
                self.special_ops.special_power_strikes
                    .record_howitzer_shell_object_spawn();
            }
        }
    }

    /// Shells of the gunship that reach the ground this tick.
    pub(crate) fn land_howitzer_shells(
        &mut self,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        use crate::game_logic::special_power_strikes::{
            SPECTRE_HOWITZER_DETONATION_FX, SPECTRE_HOWITZER_RADIUS, SPECTRE_ORBIT_DAMAGE_PER_TICK,
        };
        let now = self.timing.frame;
        let mut landed = Vec::new();
        self.weapons.gunnery.falling.retain(|&(tick, source, at)| { if tick <= now { landed.push((source, at)); } tick > now });
        for (source, at) in landed {
            let _ = self.dispatch_fx_list_at_host_position_with_effects(SPECTRE_HOWITZER_DETONATION_FX, at, effects);
            let team = self.objects.get(&source).map(|o| o.team);
            for (id, spot, _, _) in self.spectre_orbit_blast_positions() {
                if id == source || Vec3::new(spot.x - at.x, 0., spot.z - at.z).length() > SPECTRE_HOWITZER_RADIUS { continue; }
                let killed = self.apply_settled_damage_owned_with_effects(
                    id,
                    SPECTRE_ORBIT_DAMAGE_PER_TICK,
                    Some(source),
                    crate::game_logic::combat::DamageType::Explosive,
                    crate::game_logic::host_usa_pilot::HostDeathType::Exploded,
                    None,
                    effects,
                )?;
                if killed { self.mark_object_for_destruction_with_effects(id, team, effects)?; }
            }
        }
        Ok(())
    }

    #[cfg(test)]
    /// Natural shell end (HeightDie impact or MaxLifespan detonate-at-end).
    pub fn update_spectre_howitzer_shell_objects(&mut self) -> generals_sim::GameLogicResult<()> {
        self.update_spectre_howitzer_shell_objects_with_effects(&mut Default::default())
    }

    pub(crate) fn update_spectre_howitzer_shell_objects_with_effects(
        &mut self,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        use crate::game_logic::special_power_strikes::{
            SPECTRE_HOWITZER_DETONATION_FX, SPECTRE_HOWITZER_HEIGHT_DIE_INITIAL_DELAY_FRAMES,
            SPECTRE_HOWITZER_HEIGHT_DIE_TARGET_HEIGHT, SPECTRE_HOWITZER_SHELL_MAX_LIFESPAN_FRAMES,
        };
        let frame = self.timing.frame;
        // (id, detonation position) for shells that naturally end this frame.
        let due: Vec<ObjectId> = self
            .objects
            .registered()
            .filter_map(|(id, o)| {
                if !o.effects.payload.spectre_howitzer_shell {
                    return None;
                }
                let Some(exp) = o.effects.payload.spectre_howitzer_shell_expires_frame else {
                    return None;
                };
                // C++ DumbProjectileBehavior::update (:561-565): lifetime end
                // demands detonation.
                if exp <= frame {
                    return Some(*id);
                }
                // C++ HeightDieUpdate with OnlyWhenMovingDown + InitialDelay:
                // the pad-safe ground kill arms only after InitialDelay (30f)
                // past spawn AND while the shell is descending.
                let spawn_frame = exp.saturating_sub(SPECTRE_HOWITZER_SHELL_MAX_LIFESPAN_FRAMES);
                let descending = o.movement.velocity.y < 0.0;
                if frame
                    >= spawn_frame.saturating_add(SPECTRE_HOWITZER_HEIGHT_DIE_INITIAL_DELAY_FRAMES)
                    && descending
                    && o.get_position().y <= SPECTRE_HOWITZER_HEIGHT_DIE_TARGET_HEIGHT
                {
                    return Some(*id);
                }
                None
            })
            .collect();
        for id in due {
            // C++ DumbProjectileBehavior::detonate (:509-551): the detonation
            // weapon FX (ProjectileDetonationFX FX_SpectreHowitzerExplosion)
            // plays at the shell position and the projectile dies with
            // DEATH_DETONATED — the InstantDeath GENERIC routing
            // (FX_GenericMissileDeath, ALL -LASERED -DETONATED) never fires
            // for a natural detonation; it stays reserved for damage kills.
            let detonation_pos = self.objects.get(&id).map(|o| o.get_position());
            if let Some(pos) = detonation_pos {
                let _ = self.dispatch_fx_list_at_host_position_with_effects(
                    SPECTRE_HOWITZER_DETONATION_FX,
                    pos,
                    effects,
                );
                // C++ Weapon.cpp:897-941 handleProjectileDetonation — the FX
                // also registers in the host particle registry (visual parity).
                let _ = self.weapons.combat_particles.spawn_named(
                    crate::game_logic::combat_particles::CombatParticleKind::DeathExplosion,
                    SPECTRE_HOWITZER_DETONATION_FX,
                    pos,
                    frame,
                    Some(id),
                    None,
                    effects,
                );
            }
            if let Some(o) = self.objects.get_mut(&id) {
                o.status.death_type = crate::game_logic::host_usa_pilot::HostDeathType::Detonated;
                {
                    o.internal_change_health(-o.active_body_ledger.health.current);
                }
                o.status.destroyed = true;
                o.status.effectively_dead = true;
                o.effects.payload.spectre_howitzer_shell = false;
            }
            self.mark_object_for_destruction_with_effects(id, None, effects)?;
        }
        Ok(())
    }
}
