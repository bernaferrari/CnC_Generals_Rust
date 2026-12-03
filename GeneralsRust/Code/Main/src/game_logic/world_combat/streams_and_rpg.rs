//! Host combat `impl GameLogic` — `streams_and_rpg`.
//! Child of `world_combat` (itself a child of `game_logic.rs`).
#![allow(unused_imports, non_snake_case)]
use super::super::*;

impl GameLogic {
    pub fn humvee_tow_residual_fires(&self) -> u32 {
        self.humvee_tow_residual_fires
    }

    /// Apply Humvee TOW dual path splash at impact (ground 30/r5 or air 50/r5).
    pub fn apply_humvee_tow_residual_at(
        &mut self,
        impact: glam::Vec3,
        source: Option<ObjectId>,
        intended_target: Option<ObjectId>,
        air: bool,
    ) -> generals_sim::GameLogicResult<(u32, bool)> {
        self.apply_humvee_tow_residual_at_with_effects(
            impact,
            source,
            intended_target,
            air,
            &mut crate::game_logic::ScriptPresentationEffects::default(),
        )
    }

    pub(crate) fn apply_humvee_tow_residual_at_with_effects(
        &mut self,
        impact: glam::Vec3,
        source: Option<ObjectId>,
        intended_target: Option<ObjectId>,
        air: bool,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<(u32, bool)> {
        use crate::game_logic::host_humvee::{
            HUMVEE_AIR_TOW_RADIUS, HUMVEE_GROUND_TOW_RADIUS, HUMVEE_TOW_DAMAGE_TYPE,
            HUMVEE_TOW_DEATH_TYPE, HUMVEE_TOW_FIRE_AUDIO, humvee_air_tow_damage_at,
            humvee_ground_tow_damage_at,
        };

        let source_team = source
            .and_then(|sid| self.objects.get(&sid).map(|o| o.team))
            .unwrap_or(Team::Neutral);
        let radius = if air {
            HUMVEE_AIR_TOW_RADIUS
        } else {
            HUMVEE_GROUND_TOW_RADIUS
        };
        let mut hits = 0u32;
        let mut any_destroyed = false;
        let victims: Vec<(ObjectId, f32)> = self
            .objects
            .registered()
            .filter_map(|(id, obj)| {
                if !obj.is_alive() {
                    return None;
                }
                if source.map(|s| s == *id).unwrap_or(false) {
                    return None;
                }
                // Projectiles / debris skip.
                let d = (obj.get_position() - impact).length();
                if d > radius + 0.001 {
                    return None;
                }
                // Friendly fire residual: RadiusDamageAffects ALLIES ENEMIES NEUTRALS — allow all teams.
                let _ = source_team;
                let _ = intended_target;
                Some((*id, d))
            })
            .collect();
        for (vid, dist) in victims {
            let dmg = if air {
                humvee_air_tow_damage_at(dist)
            } else {
                humvee_ground_tow_damage_at(dist)
            };
            if dmg <= 0.0 {
                continue;
            }
            if let Some(v) = self.objects.get_mut(&vid) {
                let receiving_damage_id = v.id;
                let destroyed = self.apply_residual_damage_owned_with_effects(
                    receiving_damage_id,
                    dmg,
                    source,
                    crate::game_logic::armor::damage_type_from_legacy_name(HUMVEE_TOW_DAMAGE_TYPE),
                    crate::game_logic::armor::death_type_from_legacy_name(HUMVEE_TOW_DEATH_TYPE),
                    None,
                    presentation_effects,
                )?;
                let v = self
                    .objects
                    .get_mut(&receiving_damage_id)
                    .expect("bounded residual victim remains installed");
                hits = hits.saturating_add(1);
                if destroyed {
                    any_destroyed = true;
                    let team = v.team;
                    self.mark_object_for_destruction_with_effects(
                        vid,
                        Some(team),
                        presentation_effects,
                    );
                }
            }
        }
        let _ = HUMVEE_TOW_FIRE_AUDIO;
        Ok((hits, any_destroyed))
    }
    /// Apply China MiniGunner residual fire: intended-only ground/AA residual.
    pub(in super::super) fn apply_minigunner_residual_at(
        &mut self,
        impact: Vec3,
        source: Option<ObjectId>,
        intended_target: Option<ObjectId>,
        slot: u8,
    ) -> generals_sim::GameLogicResult<(u32, bool)> {
        self.apply_minigunner_residual_at_with_effects(
            impact,
            source,
            intended_target,
            slot,
            &mut crate::game_logic::ScriptPresentationEffects::default(),
        )
    }

    pub(in super::super) fn apply_minigunner_residual_at_with_effects(
        &mut self,
        impact: Vec3,
        source: Option<ObjectId>,
        intended_target: Option<ObjectId>,
        slot: u8,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<(u32, bool)> {
        use crate::game_logic::host_minigunner::{
            MINIGUNNER_AA_FIRE_AUDIO, MINIGUNNER_AIR_DAMAGE, MINIGUNNER_AIR_DAMAGE_TYPE,
            MINIGUNNER_AIR_DEATH_TYPE, MINIGUNNER_FIRE_AUDIO, MINIGUNNER_GROUND_DAMAGE,
            MINIGUNNER_GROUND_DAMAGE_TYPE, MINIGUNNER_GROUND_DEATH_TYPE, has_chain_guns_upgrade,
            is_legal_minigunner_target, minigunner_damage_with_chain_guns,
        };

        let dmg = source
            .and_then(|id| self.objects.get(&id))
            .map(|o| {
                let chain = has_chain_guns_upgrade(&o.applied_upgrades);
                // Prefer live weapon damage (already chain/horde-refreshed).
                if slot == 1 {
                    o.secondary_weapon
                        .as_ref()
                        .map(|w| w.damage)
                        .unwrap_or_else(|| {
                            minigunner_damage_with_chain_guns(MINIGUNNER_AIR_DAMAGE, chain)
                        })
                } else {
                    o.weapon.as_ref().map(|w| w.damage).unwrap_or_else(|| {
                        minigunner_damage_with_chain_guns(MINIGUNNER_GROUND_DAMAGE, chain)
                    })
                }
            })
            .unwrap_or(MINIGUNNER_GROUND_DAMAGE);

        let mut hits = 0u32;
        let mut any_destroyed = false;
        let source_team = source.and_then(|id| self.objects.get(&id).map(|o| o.team));

        let Some(tid) = intended_target else {
            return Ok((0, false));
        };
        if let Some(obj) = self.objects.get_mut(&tid) {
            let combat_kind = obj.is_kind_of(KindOf::Attackable)
                || obj.is_kind_of(KindOf::Structure)
                || obj.is_kind_of(KindOf::Infantry)
                || obj.is_kind_of(KindOf::Vehicle)
                || obj.is_kind_of(KindOf::Aircraft);
            if is_legal_minigunner_target(
                obj.is_alive(),
                source == Some(tid),
                obj.status.under_construction,
                combat_kind,
            ) {
                let (dt_name, death_name) = if slot == 1 {
                    (MINIGUNNER_AIR_DAMAGE_TYPE, MINIGUNNER_AIR_DEATH_TYPE)
                } else {
                    (MINIGUNNER_GROUND_DAMAGE_TYPE, MINIGUNNER_GROUND_DEATH_TYPE)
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
                hits = 1;
                if destroyed {
                    any_destroyed = true;
                    self.mark_object_for_destruction_with_effects(
                        tid,
                        source_team,
                        presentation_effects,
                    );
                }
            }
        }

        if slot == 1 {
            self.minigunner_residual_aa_fires = self.minigunner_residual_aa_fires.saturating_add(1);
        } else {
            self.minigunner_residual_ground_fires =
                self.minigunner_residual_ground_fires.saturating_add(1);
        }

        let audio = if slot == 1 {
            MINIGUNNER_AA_FIRE_AUDIO
        } else {
            MINIGUNNER_FIRE_AUDIO
        };
        self.queue_audio_event(
            AudioEventRequest::new(audio)
                .with_position(impact)
                .with_priority(150),
        );
        // C++ Weapon.cpp FireFX is fire-time only (shared dispatch owns the muzzle);
        // impact never spawns a second muzzle at the shooter.

        Ok((hits, any_destroyed))
    }

    /// Advance MiniGunner continuous-fire ramp residual after a successful shot.
    pub(in super::super) fn advance_minigunner_continuous_fire(
        &mut self,
        attacker_id: ObjectId,
        target_id: Option<ObjectId>,
        slot: u8,
    ) {
        use crate::game_logic::host_gattling_tank::GattlingFireLevel;
        use crate::game_logic::host_minigunner::{
            MINIGUNNER_RAPID_FIRE_AUDIO, has_chain_guns_upgrade, minigunner_air_weapon,
            minigunner_coast_until_after_shot, minigunner_ground_weapon, minigunner_on_shot_fired,
        };

        let frame = self.frame;
        let Some(obj) = self.objects.get_mut(&attacker_id) else {
            return;
        };
        let prev_level = GattlingFireLevel::from_u8(obj.continuous_fire_level);
        let prev_consec = obj.consecutive_shots_at_target;
        let prev_victim = obj.consecutive_shot_target.map(|id| id.0);
        let new_victim = target_id.map(|id| id.0);
        let coast_until = obj.continuous_fire_coast_until_frame;
        let in_horde = obj.weapon_bonus_horde;
        let nationalism = obj.weapon_bonus_nationalism;
        let chain = has_chain_guns_upgrade(&obj.applied_upgrades);

        let (new_level, consecutive, entered_fast) = minigunner_on_shot_fired(
            prev_level,
            prev_consec,
            prev_victim,
            new_victim,
            frame,
            coast_until,
        );

        obj.continuous_fire_level = new_level.as_u8();
        obj.consecutive_shots_at_target = consecutive;
        // C++ coolDown resets the victim together with the count
        // (FiringTracker.cpp:319-321); consecutive == 0 marks that reset.
        obj.consecutive_shot_target = if consecutive == 0 { None } else { target_id };
        // C++ m_frameToStartCooldown = getPossibleNextShotFrame() + coast
        // (FiringTracker.cpp:106-110): the next-shot frame was stamped with
        // the FIRED shot's (pre-promotion) delay (Weapon.cpp:2645-2647;
        // speedUp runs after firing), so the deadline uses prev_level.
        obj.continuous_fire_coast_until_frame =
            minigunner_coast_until_after_shot(frame, prev_level, in_horde, nationalism);

        // Morale bonuses are applied by the receiving weapon bonus set.
        if obj.selected_native_weapon_rule(0).is_none() {
            if let Some(w) = obj.weapon.as_mut() {
                let refreshed = minigunner_ground_weapon(new_level, chain, false, false);
                w.damage = refreshed.damage;
                w.range = refreshed.range;
                w.reload_time = refreshed.reload_time;
                w.can_target_air = false;
                w.can_target_ground = true;
            }
        }
        if obj.selected_native_weapon_rule(1).is_none() {
            if let Some(w) = obj.secondary_weapon.as_mut() {
                let refreshed = minigunner_air_weapon(new_level, chain, false, false);
                w.damage = refreshed.damage;
                w.range = refreshed.range;
                w.reload_time = refreshed.reload_time;
                w.can_target_air = true;
                w.can_target_ground = false;
            }
        }

        if new_level == GattlingFireLevel::Mean && prev_level != GattlingFireLevel::Mean {
            self.minigunner_residual_ramp_mean =
                self.minigunner_residual_ramp_mean.saturating_add(1);
        }
        let became_fast = entered_fast
            || (new_level == GattlingFireLevel::Fast && prev_level != GattlingFireLevel::Fast);
        if became_fast {
            self.minigunner_residual_ramp_fast =
                self.minigunner_residual_ramp_fast.saturating_add(1);
            // C++ FiringTracker::speedUp MEAN→FAST: getPerUnitSound("VoiceRapidFire") + setObjectID.
            self.queue_resolved_per_unit_sound(
                attacker_id,
                MINIGUNNER_RAPID_FIRE_AUDIO,
                true,
                false,
                None,
                140,
            );
        }
        let _ = slot; // slot honesty counted in apply_minigunner_residual_at
    }

    /// Refresh RPG Trooper residual from current AP Rockets upgrade tag.
    pub(in super::super) fn refresh_rpg_trooper_weapon(&mut self, object_id: ObjectId) {
        use crate::game_logic::host_rpg_trooper::{
            has_ap_rockets_upgrade, is_rpg_trooper_weapon_name, rpg_trooper_weapon,
        };
        let Some(obj) = self.objects.get_mut(&object_id) else {
            return;
        };
        if !obj
            .authored_weapon_name_for_slot(0)
            .is_some_and(is_rpg_trooper_weapon_name)
        {
            return;
        }
        let ap = has_ap_rockets_upgrade(&obj.applied_upgrades);
        let last_fire = obj.weapon.as_ref().map(|w| w.last_fire_time).unwrap_or(0.0);
        let mut w = rpg_trooper_weapon(ap);
        w.last_fire_time = last_fire;
        // C++ AP Rockets changes this weapon through WeaponBonusUpgrade, which
        // retains the concrete Weapon and its barrel cursor.
        obj.weapon = Some(w);
    }

    /// Apply AP Rockets residual tag to an RPG Trooper (damage × 1.25).
    pub fn apply_rpg_trooper_ap_rockets_upgrade(&mut self, object_id: ObjectId) -> bool {
        use crate::game_logic::host_rpg_trooper::{
            UPGRADE_GLA_AP_ROCKETS, is_rpg_trooper_weapon_name,
        };
        let Some(obj) = self.objects.get_mut(&object_id) else {
            return false;
        };
        if !obj
            .authored_weapon_name_for_slot(0)
            .is_some_and(is_rpg_trooper_weapon_name)
        {
            return false;
        }
        obj.applied_upgrades
            .insert(UPGRADE_GLA_AP_ROCKETS.to_string());
        self.rpg_trooper_residual_ap_upgrades =
            self.rpg_trooper_residual_ap_upgrades.saturating_add(1);
        self.refresh_rpg_trooper_weapon(object_id);
        true
    }
    /// Activate Missile Defender laser guided special residual: lock secondary + attack.
    ///
    /// Fail-closed: not full PreparationTime / PersistentPrepTime / LaserBeam object matrix.
    /// SpecialPower ReloadTime = 0 residual (always ready).
    /// Residual last TNT plant frame for a Tank Hunter (ReloadTime gate).
    pub fn tank_hunter_tnt_last_plant_frame(&self, object_id: ObjectId) -> Option<u32> {
        self.tank_hunter_tnt_last_frame.get(&object_id).copied()
    }
}
