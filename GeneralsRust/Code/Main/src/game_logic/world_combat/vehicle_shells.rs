//! Host combat `impl GameLogic` — `vehicle_shells`.
//! Child of `world_combat` (itself a child of `game_logic.rs`).
#![allow(unused_imports, non_snake_case)]
use super::super::*;

impl GameLogic {
    pub fn apply_scorpion_residual_at(
        &mut self,
        impact: Vec3,
        source: Option<ObjectId>,
        intended_target: Option<ObjectId>,
        slot: u8,
    ) -> generals_sim::GameLogicResult<(u32, bool)> {
        self.apply_scorpion_residual_at_with_effects(
            impact,
            source,
            intended_target,
            slot,
            &mut crate::game_logic::ScriptPresentationEffects::default(),
        )
    }

    pub(crate) fn apply_scorpion_residual_at_with_effects(
        &mut self,
        impact: Vec3,
        source: Option<ObjectId>,
        intended_target: Option<ObjectId>,
        slot: u8,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<(u32, bool)> {
        use crate::game_logic::host_scorpion::{
            SCORPION_GUN_DAMAGE_TYPE, SCORPION_GUN_DEATH_TYPE, SCORPION_GUN_FIRE_AUDIO,
            SCORPION_GUN_SPLASH_RADIUS, SCORPION_MISSILE_DAMAGE_TYPE, SCORPION_MISSILE_DEATH_TYPE,
            SCORPION_MISSILE_FIRE_AUDIO, SCORPION_MISSILE_SECONDARY_RADIUS,
            SCORPION_MISSILE_WEAPON, SCORPION_TANK_GUN, has_ap_rockets_upgrade,
            is_legal_scorpion_splash_target, salvage_tier_from_weapon_crate,
            scorpion_gun_splash_damage_at, scorpion_missile_damage_at, scorpion_scatter_aim,
            scorpion_scatter_misses_infantry,
        };

        let (source_team, gun_damage, has_ap, is_missile) = {
            let Some(sid) = source else {
                return Ok((0, false));
            };
            let Some(obj) = self.objects.get(&sid) else {
                return Ok((0, false));
            };
            // C++ splash is a property of the fired Weapon template
            // (Weapon::fireWeapon); key on the slot's authored weapon, not the
            // firing template's name.
            let authored_scorpion_weapon = obj.weapon_name_for_slot(slot).is_some_and(|w| {
                let w = w.to_ascii_lowercase();
                w.starts_with(&SCORPION_TANK_GUN.to_ascii_lowercase())
                    || w.starts_with(&SCORPION_MISSILE_WEAPON.to_ascii_lowercase())
            });
            if !authored_scorpion_weapon {
                return Ok((0, false));
            }
            let tier = salvage_tier_from_weapon_crate(obj.weapon_crate_upgrade());
            let gun_dmg = obj
                .weapon
                .as_ref()
                .map(|w| w.damage)
                .unwrap_or_else(|| tier.gun_damage());
            let ap = has_ap_rockets_upgrade(&obj.applied_upgrades);
            (obj.team, gun_dmg, ap, slot == 1)
        };

        // C++ ScorpionTankGun / ScorpionMissileWeapon ScatterRadiusVsInfantry residual.
        let mut impact = impact;
        let intended_is_infantry = intended_target
            .and_then(|id| self.objects.get(&id))
            .map(|o| o.is_kind_of(KindOf::Infantry))
            .unwrap_or(false);
        let search_radius = if is_missile {
            SCORPION_MISSILE_SECONDARY_RADIUS
        } else {
            SCORPION_GUN_SPLASH_RADIUS
        };
        if intended_is_infantry {
            let seed = crate::game_logic::weapon_bootstrap::scatter_seed_for_shot(
                source.map(|s| s.0).unwrap_or(0),
                intended_target.map(|id| id.0).unwrap_or(0),
                self.frame,
            );
            let hit_r = intended_target
                .and_then(|id| self.objects.get(&id))
                .map(|o| {
                    if o.selection_radius > 0.0 {
                        o.selection_radius
                    } else {
                        crate::game_logic::weapon_bootstrap::DEFAULT_SCATTER_HIT_RADIUS
                    }
                })
                .unwrap_or(crate::game_logic::weapon_bootstrap::DEFAULT_SCATTER_HIT_RADIUS);
            let (new_impact, scattered) = scorpion_scatter_aim(impact, true, seed);
            if scattered {
                self.scorpion_scatter_applied = self.scorpion_scatter_applied.saturating_add(1);
                impact = new_impact;
            }
            if scorpion_scatter_misses_infantry(true, seed, hit_r) {
                let intended_pos = intended_target
                    .and_then(|id| self.objects.get(&id))
                    .map(|o| o.get_position());
                if let Some(pos) = intended_pos {
                    let dx = impact.x - pos.x;
                    let dz = impact.z - pos.z;
                    let dist = (dx * dx + dz * dz).sqrt();
                    if dist > search_radius {
                        self.scorpion_scatter_misses =
                            self.scorpion_scatter_misses.saturating_add(1);
                    }
                }
            }
        }

        let impact_xz = (impact.x, impact.z);
        let mut hits = 0u32;
        let mut any_destroyed = false;
        let mut destroy_ids: Vec<(ObjectId, Option<Team>, std::sync::Weak<()>)> = Vec::new();

        let candidates: Vec<(ObjectId, f32, bool)> = self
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
                if !is_legal_scorpion_splash_target(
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
                let is_intended = intended_target == Some(*id);
                // Scatter miss residual: intended infantry outside splash is not force-hit.
                if is_intended && intended_is_infantry && dist > search_radius {
                    return None;
                }
                if is_intended || dist <= search_radius {
                    Some((*id, dist, is_intended))
                } else {
                    None
                }
            })
            .collect();

        for (id, dist, is_intended) in candidates {
            let dmg = if is_missile {
                scorpion_missile_damage_at(if is_intended { 0.0 } else { dist }, has_ap)
            } else {
                scorpion_gun_splash_damage_at(is_intended, dist, gun_damage)
            };
            if dmg <= 0.0 {
                continue;
            }
            if let Some(obj) = self.objects.get_mut(&id) {
                let (dt_name, death_name) = if is_missile {
                    (SCORPION_MISSILE_DAMAGE_TYPE, SCORPION_MISSILE_DEATH_TYPE)
                } else {
                    (SCORPION_GUN_DAMAGE_TYPE, SCORPION_GUN_DEATH_TYPE)
                };
                let receiving_damage_target_id = obj.id;
                let destroyed = self.apply_residual_damage_owned_with_effects(
                    receiving_damage_target_id,
                    dmg,
                    source,
                    crate::game_logic::armor::damage_type_from_legacy_name(dt_name),
                    crate::game_logic::armor::death_type_from_legacy_name(death_name),
                    None,
                    presentation_effects,
                )?;
                hits = hits.saturating_add(1);
                if destroyed {
                    any_destroyed = true;
                    if let Some(victim) = self.objects.get(&id) {
                        destroy_ids.push((
                            id,
                            Some(source_team),
                            std::sync::Arc::downgrade(&victim.visual_draw_identity_token),
                        ));
                    }
                }
            }
        }

        for (id, killer, victim_birth) in destroy_ids {
            if !self.objects.get(&id).is_some_and(|victim| {
                victim_birth.ptr_eq(&std::sync::Arc::downgrade(
                    &victim.visual_draw_identity_token,
                ))
            }) {
                continue;
            }
            if let Some(src) = source {
                self.award_score_the_kill_experience_with_effects_and_interpreter(
                    src,
                    id,
                    None,
                    presentation_effects,
                )?;
            }
            if self.objects.get(&id).is_some_and(|victim| {
                victim_birth.ptr_eq(&std::sync::Arc::downgrade(
                    &victim.visual_draw_identity_token,
                ))
            }) {
                self.mark_object_for_destruction_with_effects(id, killer, presentation_effects);
            }
        }

        self.scorpion_residual_fires = self.scorpion_residual_fires.saturating_add(1);
        self.scorpion_residual_units_hit = self.scorpion_residual_units_hit.saturating_add(hits);
        if is_missile {
            self.scorpion_residual_missile_fires =
                self.scorpion_residual_missile_fires.saturating_add(1);
        }

        let audio = if is_missile {
            SCORPION_MISSILE_FIRE_AUDIO
        } else {
            SCORPION_GUN_FIRE_AUDIO
        };
        self.queue_audio_event(
            AudioEventRequest::new(audio)
                .with_position(impact)
                .with_priority(150),
        );
        // C++ Weapon.cpp FireFX is fire-time only (shared dispatch owns the muzzle);
        // impact uses ProjectileDetonateFX, never a second muzzle at the shooter.

        Ok((hits, any_destroyed))
    }

    /// Apply Laser Missiles residual tag + rebind Raptor jet missile damage.
    pub fn apply_raptor_laser_missiles_upgrade(&mut self, object_id: ObjectId) -> bool {
        use crate::game_logic::host_raptor::{
            UPGRADE_AMERICA_LASER_MISSILES, authors_raptor_missile, has_laser_missiles_upgrade,
            raptor_weapon,
        };
        let Some(obj) = self.objects.get_mut(&object_id) else {
            return false;
        };
        // hq-2qedt.249: key on authored Raptor missile PRIMARY (WeaponStore identity).
        if !crate::game_logic::host_raptor::authors_raptor_missile(
            obj.authored_primary_weapon_names(),
            None,
        ) {
            return false;
        }
        let king = crate::game_logic::host_raptor::authors_raptor_missile(
            obj.authored_primary_weapon_names(),
            Some(true),
        );
        obj.applied_upgrades
            .insert(UPGRADE_AMERICA_LASER_MISSILES.to_string());
        let laser = has_laser_missiles_upgrade(&obj.applied_upgrades);
        let mut w = raptor_weapon(king, laser);
        // Preserve fire clock if already mid-combat.
        if let Some(prev) = obj.weapon.as_ref() {
            w.last_fire_time = prev.last_fire_time;
        }
        // C++ WeaponBonusUpgrade updates the existing Raptor weapon in place;
        // retain its current barrel cursor rather than treating this as a
        // WeaponSet replacement.
        obj.weapon = Some(w);
        self.raptor_residual_laser_missiles_upgrades = self
            .raptor_residual_laser_missiles_upgrades
            .saturating_add(1);
        true
    }

    pub fn apply_raptor_residual_at(
        &mut self,
        impact: Vec3,
        source: Option<ObjectId>,
        intended_target: Option<ObjectId>,
    ) -> generals_sim::GameLogicResult<(u32, bool)> {
        self.apply_raptor_residual_at_with_effects(
            impact,
            source,
            intended_target,
            &mut crate::game_logic::ScriptPresentationEffects::default(),
        )
    }

    pub(crate) fn apply_raptor_residual_at_with_effects(
        &mut self,
        impact: Vec3,
        source: Option<ObjectId>,
        intended_target: Option<ObjectId>,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<(u32, bool)> {
        use crate::game_logic::host_raptor::{
            RAPTOR_DAMAGE_TYPE, RAPTOR_DEATH_TYPE, RAPTOR_FIRE_AUDIO, RAPTOR_PRIMARY_RADIUS,
            has_laser_missiles_upgrade, is_king_raptor_template, is_legal_raptor_target,
            raptor_damage_at, raptor_scatter_aim, raptor_scatter_misses_infantry,
        };

        let (source_team, is_king, has_laser) = {
            if let Some(sid) = source {
                if let Some(obj) = self.objects.get(&sid) {
                    (
                        obj.team,
                        crate::game_logic::host_raptor::authors_raptor_missile(
                            obj.authored_primary_weapon_names(),
                            Some(true),
                        ),
                        has_laser_missiles_upgrade(&obj.applied_upgrades),
                    )
                } else {
                    (Team::Neutral, false, false)
                }
            } else {
                (Team::Neutral, false, false)
            }
        };

        // C++ RaptorJetMissileWeapon ScatterRadiusVsInfantry residual on instant apply.
        let mut impact = impact;
        let intended_is_infantry = intended_target
            .and_then(|id| self.objects.get(&id))
            .map(|o| o.is_kind_of(KindOf::Infantry))
            .unwrap_or(false);
        if intended_is_infantry {
            let seed = crate::game_logic::weapon_bootstrap::scatter_seed_for_shot(
                source.map(|s| s.0).unwrap_or(0),
                intended_target.map(|id| id.0).unwrap_or(0),
                self.frame,
            );
            let hit_r = intended_target
                .and_then(|id| self.objects.get(&id))
                .map(|o| {
                    if o.selection_radius > 0.0 {
                        o.selection_radius
                    } else {
                        crate::game_logic::weapon_bootstrap::DEFAULT_SCATTER_HIT_RADIUS
                    }
                })
                .unwrap_or(crate::game_logic::weapon_bootstrap::DEFAULT_SCATTER_HIT_RADIUS);
            let (new_impact, scattered) = raptor_scatter_aim(impact, true, seed);
            if scattered {
                self.raptor_scatter_applied = self.raptor_scatter_applied.saturating_add(1);
                impact = new_impact;
            }
            if raptor_scatter_misses_infantry(true, seed, hit_r) {
                let intended_pos = intended_target
                    .and_then(|id| self.objects.get(&id))
                    .map(|o| o.get_position());
                if let Some(pos) = intended_pos {
                    let dx = impact.x - pos.x;
                    let dz = impact.z - pos.z;
                    let dist = (dx * dx + dz * dz).sqrt();
                    if dist > RAPTOR_PRIMARY_RADIUS {
                        self.raptor_scatter_misses = self.raptor_scatter_misses.saturating_add(1);
                    }
                }
            }
        }

        let impact_xz = (impact.x, impact.z);
        let mut hits = 0u32;
        let mut any_destroyed = false;
        let mut destroy_ids: Vec<(ObjectId, Option<Team>, std::sync::Weak<()>)> = Vec::new();

        let candidates: Vec<(ObjectId, f32, bool)> = self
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
                if !is_legal_raptor_target(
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
                let is_intended = intended_target == Some(*id);
                // Scatter miss residual: intended infantry outside splash is not force-hit.
                if is_intended && intended_is_infantry && dist > RAPTOR_PRIMARY_RADIUS {
                    return None;
                }
                if is_intended || dist <= RAPTOR_PRIMARY_RADIUS {
                    Some((*id, dist, is_intended))
                } else {
                    None
                }
            })
            .collect();

        for (id, dist, is_intended) in candidates {
            let dmg = raptor_damage_at(if is_intended { 0.0 } else { dist }, is_king, has_laser);
            if dmg <= 0.0 {
                continue;
            }
            if let Some(obj) = self.objects.get_mut(&id) {
                let receiving_damage_target_id = obj.id;
                let destroyed = self.apply_residual_damage_owned_with_effects(
                    receiving_damage_target_id,
                    dmg,
                    source,
                    crate::game_logic::armor::damage_type_from_legacy_name(RAPTOR_DAMAGE_TYPE),
                    crate::game_logic::armor::death_type_from_legacy_name(RAPTOR_DEATH_TYPE),
                    None,
                    presentation_effects,
                )?;
                hits = hits.saturating_add(1);
                if destroyed {
                    any_destroyed = true;
                    if let Some(victim) = self.objects.get(&id) {
                        destroy_ids.push((
                            id,
                            Some(source_team),
                            std::sync::Arc::downgrade(&victim.visual_draw_identity_token),
                        ));
                    }
                }
            }
        }

        for (id, killer, victim_birth) in destroy_ids {
            if !self.objects.get(&id).is_some_and(|victim| {
                victim_birth.ptr_eq(&std::sync::Arc::downgrade(
                    &victim.visual_draw_identity_token,
                ))
            }) {
                continue;
            }
            if let Some(src) = source {
                self.award_score_the_kill_experience_with_effects_and_interpreter(
                    src,
                    id,
                    None,
                    presentation_effects,
                )?;
            }
            if self.objects.get(&id).is_some_and(|victim| {
                victim_birth.ptr_eq(&std::sync::Arc::downgrade(
                    &victim.visual_draw_identity_token,
                ))
            }) {
                self.mark_object_for_destruction_with_effects(id, killer, presentation_effects);
            }
        }

        self.raptor_residual_fires = self.raptor_residual_fires.saturating_add(1);
        self.raptor_residual_units_hit = self.raptor_residual_units_hit.saturating_add(hits);

        self.queue_audio_event(
            AudioEventRequest::new(RAPTOR_FIRE_AUDIO)
                .with_position(impact)
                .with_priority(150),
        );
        // C++ Weapon.cpp FireFX is fire-time only (shared dispatch owns the muzzle);
        // impact uses ProjectileDetonateFX, never a second muzzle at the shooter.

        Ok((hits, any_destroyed))
    }

    /// Apply BlackNapalm residual to a China MiG (PLAYER_UPGRADE fire-field residual).
    pub fn apply_mig_black_napalm_upgrade(&mut self, object_id: ObjectId) -> bool {
        use crate::game_logic::host_mig::{
            UPGRADE_CHINA_BLACK_NAPALM, authors_mig_missile, mig_loadout, mig_weapon_name,
        };
        let Some(obj) = self.objects.get_mut(&object_id) else {
            return false;
        };
        // hq-2qedt.248: gate on authored standard MiG missile PRIMARY, not template name.
        if !crate::game_logic::host_mig::authors_mig_missile(
            obj.authored_primary_weapon_names(),
            Some(false),
        ) {
            return false;
        }
        obj.applied_upgrades
            .insert(UPGRADE_CHINA_BLACK_NAPALM.to_string());
        let loadout = mig_loadout(false, &obj.applied_upgrades);
        // C++ WeaponSetUpgrade → WEAPONSET_PLAYER_UPGRADE → updateWeaponSet
        // (hq-2qedt.194): bind the authored PLAYER_UPGRADE row's PRIMARY, else
        // the upgrade's retail weapon identity from the WeaponStore — never
        // name-built mig_weapon() stats.
        let name = obj
            .authored_player_upgrade_weapon_name(0)
            .unwrap_or(mig_weapon_name(loadout))
            .to_string();
        let Some(mut w) = self
            .with_own_services(|| crate::game_logic::ThingTemplate::weapon_from_host_store(&name))
        else {
            return false;
        };
        let Some(obj) = self.objects.get_mut(&object_id) else {
            return false;
        };
        if let Some(prev) = obj.weapon.as_ref() {
            w.last_fire_time = prev.last_fire_time;
        }
        let _ = obj.replace_weapon_set_slot(0, Some(w));
        self.mig_residual_black_napalm_upgrades =
            self.mig_residual_black_napalm_upgrades.saturating_add(1);
        true
    }

    /// Apply Tactical Nuke MiG residual to a Nuke General MiG.
    pub fn apply_mig_tactical_nuke_upgrade(&mut self, object_id: ObjectId) -> bool {
        use crate::game_logic::host_mig::{
            UPGRADE_CHINA_TACTICAL_NUKE_MIG, authors_mig_missile, mig_loadout, mig_weapon_name,
        };
        let Some(obj) = self.objects.get_mut(&object_id) else {
            return false;
        };
        // hq-2qedt.248: gate on authored Nuke MiG missile PRIMARY, not template name.
        if !crate::game_logic::host_mig::authors_mig_missile(
            obj.authored_primary_weapon_names(),
            Some(true),
        ) {
            return false;
        }
        obj.applied_upgrades
            .insert(UPGRADE_CHINA_TACTICAL_NUKE_MIG.to_string());
        let loadout = mig_loadout(true, &obj.applied_upgrades);
        // C++ WeaponSetUpgrade → WEAPONSET_PLAYER_UPGRADE → updateWeaponSet
        // (hq-2qedt.194): bind the authored PLAYER_UPGRADE row's PRIMARY, else
        // the upgrade's retail weapon identity from the WeaponStore — never
        // name-built mig_weapon() stats.
        let name = obj
            .authored_player_upgrade_weapon_name(0)
            .unwrap_or(mig_weapon_name(loadout))
            .to_string();
        let Some(mut w) = self
            .with_own_services(|| crate::game_logic::ThingTemplate::weapon_from_host_store(&name))
        else {
            return false;
        };
        let Some(obj) = self.objects.get_mut(&object_id) else {
            return false;
        };
        if let Some(prev) = obj.weapon.as_ref() {
            w.last_fire_time = prev.last_fire_time;
        }
        let _ = obj.replace_weapon_set_slot(0, Some(w));
        self.mig_residual_tactical_nuke_upgrades =
            self.mig_residual_tactical_nuke_upgrades.saturating_add(1);
        true
    }

    pub fn apply_mig_residual_at(
        &mut self,
        impact: Vec3,
        source: Option<ObjectId>,
        intended_target: Option<ObjectId>,
    ) -> generals_sim::GameLogicResult<(u32, bool)> {
        self.apply_mig_residual_at_with_effects(
            impact,
            source,
            intended_target,
            &mut crate::game_logic::ScriptPresentationEffects::default(),
        )
    }

    pub(crate) fn apply_mig_residual_at_with_effects(
        &mut self,
        impact: Vec3,
        source: Option<ObjectId>,
        intended_target: Option<ObjectId>,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<(u32, bool)> {
        use crate::game_logic::host_mig::{
            MIG_BLACK_DAMAGE_TYPE, MIG_BLACK_DEATH_TYPE, MIG_DAMAGE_TYPE, MIG_DEATH_TYPE,
            MIG_FIRE_AUDIO, MIG_PRIMARY_RADIUS, MigLoadout, is_legal_mig_target,
            is_nuke_mig_template, mig_damage_at, mig_fire_field_upgraded, mig_loadout,
            mig_scatter_aim, mig_scatter_misses_infantry, mig_secondary_radius,
            mig_spawns_fire_field, mig_spawns_radiation,
        };

        let (source_team, loadout) = {
            if let Some(sid) = source {
                if let Some(obj) = self.objects.get(&sid) {
                    (
                        obj.team,
                        mig_loadout(
                            crate::game_logic::host_mig::authors_mig_missile(
                                obj.authored_primary_weapon_names(),
                                Some(true),
                            ),
                            &obj.applied_upgrades,
                        ),
                    )
                } else {
                    (Team::Neutral, MigLoadout::Standard)
                }
            } else {
                (Team::Neutral, MigLoadout::Standard)
            }
        };

        // C++ NapalmMissileWeapon ScatterRadiusVsInfantry residual on instant apply.
        let mut impact = impact;
        let intended_is_infantry = intended_target
            .and_then(|id| self.objects.get(&id))
            .map(|o| o.is_kind_of(KindOf::Infantry))
            .unwrap_or(false);
        let mut intended_scatter_miss = false;
        if intended_is_infantry {
            let seed = crate::game_logic::weapon_bootstrap::scatter_seed_for_shot(
                source.map(|s| s.0).unwrap_or(0),
                intended_target.map(|id| id.0).unwrap_or(0),
                self.frame,
            );
            let hit_r = intended_target
                .and_then(|id| self.objects.get(&id))
                .map(|o| {
                    if o.selection_radius > 0.0 {
                        o.selection_radius
                    } else {
                        crate::game_logic::weapon_bootstrap::DEFAULT_SCATTER_HIT_RADIUS
                    }
                })
                .unwrap_or(crate::game_logic::weapon_bootstrap::DEFAULT_SCATTER_HIT_RADIUS);
            let (new_impact, scattered) = mig_scatter_aim(impact, true, seed);
            if scattered {
                self.mig_scatter_applied = self.mig_scatter_applied.saturating_add(1);
                impact = new_impact;
            }
            if mig_scatter_misses_infantry(true, seed, hit_r) {
                let intended_pos = intended_target
                    .and_then(|id| self.objects.get(&id))
                    .map(|o| o.get_position());
                if let Some(pos) = intended_pos {
                    let dx = impact.x - pos.x;
                    let dz = impact.z - pos.z;
                    let dist = (dx * dx + dz * dz).sqrt();
                    // Outside primary: not force-hit. Secondary splash may still apply by dist.
                    if dist > MIG_PRIMARY_RADIUS {
                        self.mig_scatter_misses = self.mig_scatter_misses.saturating_add(1);
                        intended_scatter_miss = true;
                    }
                }
            }
        }

        let max_radius = mig_secondary_radius(loadout);
        let impact_xz = (impact.x, impact.z);
        let mut hits = 0u32;
        let mut any_destroyed = false;
        let mut destroy_ids: Vec<(ObjectId, Option<Team>, std::sync::Weak<()>)> = Vec::new();

        let candidates: Vec<(ObjectId, f32, bool)> = self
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
                if !is_legal_mig_target(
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
                let is_intended = intended_target == Some(*id);
                // Scatter miss residual: intended infantry outside primary is not force-hit
                // (secondary splash may still apply via distance).
                if is_intended && intended_scatter_miss {
                    if dist > max_radius {
                        return None;
                    }
                    // Keep as splash-only (not force primary).
                    return Some((*id, dist, false));
                }
                if is_intended || dist <= max_radius {
                    Some((*id, dist, is_intended))
                } else {
                    None
                }
            })
            .collect();

        for (id, dist, is_intended) in candidates {
            let dmg = mig_damage_at(if is_intended { 0.0 } else { dist }, loadout);
            if dmg <= 0.0 {
                continue;
            }
            if let Some(obj) = self.objects.get_mut(&id) {
                let (dt_name, death_name) = match loadout {
                    MigLoadout::BlackNapalm => (MIG_BLACK_DAMAGE_TYPE, MIG_BLACK_DEATH_TYPE),
                    MigLoadout::NukeBase | MigLoadout::NukeTactical => {
                        (MIG_BLACK_DAMAGE_TYPE, MIG_BLACK_DEATH_TYPE)
                    }
                    MigLoadout::Standard => (MIG_DAMAGE_TYPE, MIG_DEATH_TYPE),
                };
                let receiving_damage_target_id = obj.id;
                let destroyed = self.apply_residual_damage_owned_with_effects(
                    receiving_damage_target_id,
                    dmg,
                    source,
                    crate::game_logic::armor::damage_type_from_legacy_name(dt_name),
                    crate::game_logic::armor::death_type_from_legacy_name(death_name),
                    None,
                    presentation_effects,
                )?;
                hits = hits.saturating_add(1);
                if destroyed {
                    any_destroyed = true;
                    if let Some(victim) = self.objects.get(&id) {
                        destroy_ids.push((
                            id,
                            Some(source_team),
                            std::sync::Arc::downgrade(&victim.visual_draw_identity_token),
                        ));
                    }
                }
            }
        }

        for (id, killer, victim_birth) in destroy_ids {
            if !self.objects.get(&id).is_some_and(|victim| {
                victim_birth.ptr_eq(&std::sync::Arc::downgrade(
                    &victim.visual_draw_identity_token,
                ))
            }) {
                continue;
            }
            if let Some(src) = source {
                self.award_score_the_kill_experience_with_effects_and_interpreter(
                    src,
                    id,
                    None,
                    presentation_effects,
                )?;
            }
            if self.objects.get(&id).is_some_and(|victim| {
                victim_birth.ptr_eq(&std::sync::Arc::downgrade(
                    &victim.visual_draw_identity_token,
                ))
            }) {
                self.mark_object_for_destruction_with_effects(id, killer, presentation_effects);
            }
        }

        // Residual field residual at impact (FireField or SmallRadiation).
        if let Some(sid) = source {
            if mig_spawns_fire_field(loadout) {
                let upgraded = mig_fire_field_upgraded(loadout);
                let _ = self.spawn_inferno_fire_zone_with_effects(
                    sid,
                    source_team,
                    impact,
                    upgraded,
                    presentation_effects,
                );
                self.mig_residual_fire_fields = self.mig_residual_fire_fields.saturating_add(1);
            } else if mig_spawns_radiation(loadout) {
                let _ =
                    self.nuclear_tanks
                        .spawn_radiation_zone(sid, source_team, impact, self.frame);
                self.mig_residual_radiation_fields =
                    self.mig_residual_radiation_fields.saturating_add(1);
            }
        }

        self.mig_residual_fires = self.mig_residual_fires.saturating_add(1);
        self.mig_residual_units_hit = self.mig_residual_units_hit.saturating_add(hits);

        self.queue_audio_event(
            AudioEventRequest::new(MIG_FIRE_AUDIO)
                .with_position(impact)
                .with_priority(150),
        );
        // C++ Weapon.cpp FireFX is fire-time only (shared dispatch owns the muzzle);
        // impact uses ProjectileDetonateFX, never a second muzzle at the shooter.

        Ok((hits, any_destroyed))
    }

}
