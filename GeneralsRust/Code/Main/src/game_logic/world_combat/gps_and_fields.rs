//! Host combat `impl GameLogic` — `gps_and_fields`.
//! Child of `world_combat` (itself a child of `game_logic.rs`).
#![allow(unused_imports, non_snake_case)]
use super::super::*;
use game_engine::common::game_common::Relationship;
impl GameLogic {
    #[cfg(test)]
    /// Activate GPS Scrambler residual: GrantStealth to ally vehicles/infantry in radius.
    ///
    /// Matches retail SuperweaponGPSScrambler → GPSScrambler_InvisibleMarker:
    /// - FinalRadius residual 100 (RadiusCursorRadius / GrantStealth FinalRadius)
    /// - KindOf VEHICLE | INFANTRY, C++ ALLOW_ALLIES (same player or allied players)
    /// - receiveGrant when the target has StealthUpdate (C++ getStealth()):
    ///   authored innate_stealth **or** default VEHICLE|INFANTRY module
    ///   (ThingTemplate.cpp:384-409), then Drawable::flashAsSelected
    /// - Skips bomb-truck disguise residual by name (C++ canDisguise skip)
    /// Returns true when the residual activation was recorded (even if 0 targets).
    pub fn activate_gps_scrambler(
        &mut self,
        player_id: u32,
        location: Vec3,
        caster_id: Option<ObjectId>,
    ) -> bool {
        self.activate_gps_scrambler_with_effects(
            player_id,
            location,
            caster_id,
            &mut crate::game_logic::ScriptPresentationEffects::default(),
        )
    }

    pub(crate) fn activate_gps_scrambler_with_effects(
        &mut self,
        player_id: u32,
        location: Vec3,
        caster_id: Option<ObjectId>,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> bool {
        use crate::game_logic::host_gps_scrambler::{
            GPS_SCRAMBLER_ACTIVATE_AUDIO, GPS_SCRAMBLER_START_RADIUS, HostGpsScrambler,
            in_gps_scrambler_radius_2d, is_legal_gps_scrambler_target,
        };

        let frame = self.frame;
        let center = (location.x, location.z);

        let caster_team = caster_id
            .and_then(|cid| self.objects.get(&cid).map(|o| o.team))
            .unwrap_or_else(|| match player_id {
                0 => Team::USA,
                1 => Team::China,
                2 => Team::GLA,
                _ => Team::Neutral,
            });

        let candidates: Vec<(ObjectId, bool, bool, bool, bool, bool, bool)> = self
            .objects
            .registered()
            .filter_map(|(id, obj)| {
                if !obj.is_alive() {
                    return None;
                }
                // Residual: never grant to the invisible marker/caster building itself
                // when it is a structure (command center). Units at caster pos still ok.
                let pos = obj.get_position();
                // GrantStealthBehavior StartRadius residual (grow expands later).
                if !in_gps_scrambler_radius_2d(center, (pos.x, pos.z), GPS_SCRAMBLER_START_RADIUS) {
                    return None;
                }
                let is_vehicle = obj.is_kind_of(KindOf::Vehicle);
                let is_infantry = obj.is_kind_of(KindOf::Infantry);
                let is_ally = self.gps_grant_is_ally(player_id, caster_id, caster_team, obj);
                let under_construction =
                    obj.status.under_construction || obj.construction_percent + 0.001 < 1.0;
                // C++ receiveGrant skips canDisguise() (StealthUpdate.cpp:184-185).
                let is_disguise = obj.stealth_can_disguise();
                let has_stealth_module = obj.has_gps_stealth_module();
                Some((
                    *id,
                    is_vehicle,
                    is_infantry,
                    is_ally,
                    under_construction,
                    is_disguise,
                    has_stealth_module,
                ))
            })
            .collect();

        let mut grants: u32 = 0;
        for (
            id,
            is_vehicle,
            is_infantry,
            is_ally,
            under_construction,
            is_disguise,
            has_stealth_module,
        ) in candidates
        {
            if !is_legal_gps_scrambler_target(
                is_vehicle,
                is_infantry,
                true,
                is_ally,
                under_construction,
                is_disguise,
                has_stealth_module,
            ) {
                continue;
            }
            let Some(target) = self.objects.get(&id) else {
                continue;
            };
            if !target.is_alive() {
                continue;
            }
            let was_stealthed = target.is_effectively_stealthed();
            self.receive_stealth_grant(id, true, 0);
            let Some(target) = self.objects.get_mut(&id) else {
                continue;
            };
            // C++ grantStealthToObject: receiveGrant() then draw->flashAsSelected().
            target.flash_as_selected();
            // Count new grants and refreshes as residual grant events for honesty.
            if !was_stealthed || target.is_effectively_stealthed() {
                grants = grants.saturating_add(1);
            }
        }

        // C++ OCL SUPERWEAPON_GPSScrambler → GPSScrambler_InvisibleMarker residual.
        // The invoker object threads the exact controlling player into the
        // CreateObject nugget ownership (ObjectCreationList.cpp:1302-1305).
        let marker_id = self.spawn_gps_scrambler_marker_with_effects(
            caster_team,
            location,
            caster_id,
            presentation_effects,
        );

        let entry_id = self.gps_scramblers.alloc_id();
        self.gps_scramblers.record_activation(HostGpsScrambler {
            id: entry_id,
            player_id,
            location,
            radius: GPS_SCRAMBLER_START_RADIUS,
            activate_frame: frame,
            caster_id,
            grants,
            grow_index: 0,
            growing: true,
            marker_id,
        });

        // C++ SuperweaponLaunched GPS Scrambler EVA residual.
        self.try_eva_special_launched_misc_owned(Some(player_id), caster_team, "gps");

        self.queue_audio_event(
            AudioEventRequest::new(GPS_SCRAMBLER_ACTIVATE_AUDIO)
                .with_position(location)
                .with_priority(180),
        );
        let _ = self.combat_particles.spawn(
            CombatParticleKind::WeaponImpact,
            location,
            frame,
            caster_id,
            None,
        );

        true
    }

    /// C++ PartitionFilterRelationship(self, ALLOW_ALLIES).
    /// Same player or allied players; leftover fallback is same non-neutral team.
    pub(in super::super) fn gps_grant_is_ally(
        &self,
        caster_player_id: u32,
        caster_id: Option<ObjectId>,
        caster_team: Team,
        obj: &Object,
    ) -> bool {
        use game_engine::common::game_common::Relationship;
        let caster_owner = caster_id
            .and_then(|id| self.objects.get(&id))
            .and_then(|c| self.player_owner_for_host_object(c))
            .or(Some(caster_player_id));
        let obj_owner = self.player_owner_for_host_object(obj);
        match (caster_owner, obj_owner) {
            (Some(a), Some(b)) => self.player_relationship(a, b) == Relationship::Allies,
            _ => obj.team == caster_team && caster_team != Team::Neutral,
        }
    }


    /// ActiveBody.cpp:1280-1286 reaches ProjectileUpdateInterface on the
    /// subdued edge. MissileAIUpdate.cpp:777-809 chooses the tracked victim's
    /// live position when present (otherwise the existing machine goal),
    /// consumes exactly two logic-random scatter draws in X then ground-Y
    /// order, clears the object lock, and preserves the missile flight phase.
    /// The combat projectile owns that machine state; Object only owns the
    /// arithmetic edge that led here.
    pub(crate) fn jam_combat_projectile_after_subdual_edge(&mut self, missile_id: ObjectId) {
        let Some((base, scatter)) = (|| {
            let projectile = self.combat_system.get_projectiles().get(&missile_id)?;
            if !matches!(
                projectile.flight,
                Some(generals_sim::combat::projectile_flight::ProjectileFlight::Missile(_))
            ) || projectile.missile_is_jammed()
            {
                // MissileAIUpdate.cpp:777-780 returns before the model condition,
                // target mutation, or either RNG draw once m_isJammed is set.
                return None;
            }
            Some((
                projectile
                    .target_id
                    .and_then(|target| self.objects.get(&target).map(|object| object.get_position()))
                    .unwrap_or(projectile.target_position),
                self.projectile_definitions
                    .missile_distance_scatter_when_jammed(&projectile.projectile_object_name),
            ))
        })() else {
            return;
        };

        let random = &self.logic_random;
        let (sx, sz) = crate::game_logic::host_ecm_jam::ecm_missile_scatter_offset_with_radius(
            scatter,
            |lo, hi| random.next_int(lo, hi),
        );
        let scattered_x = base.x + sx;
        let scattered_z = base.z + sz;
        let scattered_y = self
            .terrain_height_at(glam::Vec3::new(scattered_x, 0.0, scattered_z))
            .unwrap_or(0.0);
        let scattered_target = glam::Vec3::new(scattered_x, scattered_y, scattered_z);
        if let Some(projectile) = self.combat_system.projectile_mut(missile_id)
            && projectile.jam_missile(scattered_target)
        {
            if let Some(object) = self.objects.get_mut(&missile_id) {
                object.model_condition_bits |=
                    1u128 << crate::game_logic::host_enum_table_residual::jammed_model_bit();
            }
            self.ecm_missiles_jammed = self.ecm_missiles_jammed.saturating_add(1);
        }
    }

    #[cfg(test)]
    pub fn update_microwave_disable(&mut self) -> generals_sim::GameLogicResult<()> {
        self.update_microwave_disable_with_effects(
            &mut crate::game_logic::ScriptPresentationEffects::default(),
        )
    }

    pub(crate) fn update_microwave_disable_with_effects(
        &mut self,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        use crate::game_logic::host_microwave::{
            HOST_MICROWAVE_DELAY_FRAMES, HOST_MICROWAVE_DISABLE_RANGE,
            HOST_MICROWAVE_SUBDUAL_PULSE, MICROWAVE_DISABLE_AUDIO, in_microwave_range_2d,
            is_legal_microwave_disable_target, is_microwave_hostile_team, is_microwave_tank,
            seed_microwave_subdual_if_unauthored, should_microwave_disable,
        };
        use std::collections::HashSet;

        // Snapshot microwave tanks that are actively attacking.
        let cookers: Vec<(
            ObjectId,
            Team,
            Option<u32>,
            Option<u32>,
            String,
            ObjectId,
            f32,
            f32,
        )> = self
            .objects
            .registered()
            .filter_map(|(id, obj)| {
                if !obj.is_alive()
                    || !obj
                        .get_template()
                        .legacy_traits_for_name(&obj.template_name)
                        .map_or_else(
                            || is_microwave_tank(&obj.template_name),
                            |traits| traits.microwave_tank,
                        )
                {
                    return None;
                }
                if obj.status.under_construction || obj.construction_percent + 0.001 < 1.0 {
                    return None;
                }
                if obj.status.disabled_unmanned
                    || obj.status.disabled_hacked
                    || obj.status.disabled_emp
                    || obj.status.disabled_subdued
                {
                    return None;
                }
                if !obj.status.attacking {
                    return None;
                }
                let target_id = obj.target?;
                let pos = obj.get_position();
                Some((
                    *id,
                    obj.team,
                    obj.owner_player_id,
                    obj.team_instance_id,
                    obj.team_instance_name.clone(),
                    target_id,
                    pos.x,
                    pos.z,
                ))
            })
            .collect();

        let mut covered: HashSet<ObjectId> = HashSet::new();
        let mut first_grant_pos: Option<glam::Vec3> = None;

        for (
            _cooker_id,
            cooker_team,
            cooker_owner,
            cooker_team_id,
            cooker_team_instance,
            target_id,
            cx,
            cz,
        ) in &cookers
        {
            let Some(target) = self.objects.get(target_id) else {
                continue;
            };
            if !target.is_alive() {
                continue;
            }
            let is_structure =
                target.is_kind_of(KindOf::Structure) || target.object_type == ObjectType::Building;
            let rel = GameLogic::object_relationship_from_identities(
                &self.team_factory,
                &self.players,
                target.owner_player_id,
                target.team_instance_id,
                &target.team_instance_name,
                *cooker_owner,
                *cooker_team_id,
                cooker_team_instance,
            );
            let same_team = rel == Relationship::Allies;
            let target_neutral = rel == Relationship::Neutral;
            let cooker_neutral = *cooker_team == Team::Neutral;
            let enemy_or_neutral =
                is_microwave_hostile_team(cooker_neutral, same_team, target_neutral);
            if !is_legal_microwave_disable_target(
                is_structure,
                true,
                enemy_or_neutral,
                target.status.under_construction,
            ) {
                continue;
            }
            let tpos = target.get_position();
            if !in_microwave_range_2d((*cx, *cz), (tpos.x, tpos.z), HOST_MICROWAVE_DISABLE_RANGE) {
                continue;
            }
            if !should_microwave_disable(true, true, true, true, true, true) {
                continue;
            }
            if first_grant_pos.is_none() && !target.status.disabled_subdued {
                first_grant_pos = Some(tpos);
            }
            covered.insert(*target_id);
        }

        let mut new_grants = 0u32;
        let mut refresh_ticks = 0u32;
        let pulse = self.frame % HOST_MICROWAVE_DELAY_FRAMES.max(1) == 0;
        if pulse {
            for target_id in &covered {
                let Some(target) = self.objects.get_mut(target_id) else {
                    continue;
                };
                if !target.is_alive() {
                    continue;
                }
                let max_h = target.health.maximum.max(target.max_health);
                let ledger = &mut target.active_body_ledger;
                seed_microwave_subdual_if_unauthored(
                    &mut ledger.subdual_damage_cap,
                    &mut ledger.subdual_heal_rate_frames,
                    &mut ledger.subdual_heal_amount,
                    max_h,
                );
                let was = target.is_subdued();
                // C++ ActiveBody.cpp:471-487 SUBDUAL_BUILDING — no HP; disable
                // when currentSubdual >= maxHealth (:1292-1294).
                let receiving_damage_id = target.id;
                let _ = self.apply_residual_damage_owned_with_effects(
                    receiving_damage_id,
                    HOST_MICROWAVE_SUBDUAL_PULSE,
                    None,
                    crate::game_logic::combat::DamageType::SubdualBuilding,
                    crate::game_logic::host_usa_pilot::HostDeathType::from_host_damage_type(
                        crate::game_logic::combat::DamageType::SubdualBuilding,
                    ),
                    None,
                    presentation_effects,
                )?;
                let target = self
                    .objects
                    .get_mut(&receiving_damage_id)
                    .expect("bounded residual victim remains installed");
                if !was && target.is_subdued() {
                    new_grants = new_grants.saturating_add(1);
                } else if target.is_subdued() {
                    refresh_ticks = refresh_ticks.saturating_add(1);
                }
                self.microwaves.record_disable_weapon_pulse();
            }
        }

        // Do not instantly clear when the beam drops — SubdualDamageHelper heals.
        let still_disabled = self
            .objects
            .registered_values()
            .filter(|o| o.status.disabled_subdued && o.is_alive())
            .count() as u32;

        for _ in 0..new_grants {
            self.microwaves.record_disable_grant();
        }
        for _ in 0..refresh_ticks {
            self.microwaves.record_disable_refresh();
        }
        self.microwaves.set_currently_disabled(still_disabled);

        // C++ LaserName MicrowaveDisableStream residual attach (bone WEAPON02).
        // Spawn short-lived beam Things + presentation ResidualWeaponLaser per cook link.
        {
            use crate::game_logic::host_microwave::{
                HOST_MICROWAVE_LASER_BONE, HOST_MICROWAVE_LASER_NAME,
            };
            use crate::game_logic::host_weapon_laser::ResidualWeaponLaser;

            let mut laser_links: Vec<(ObjectId, ObjectId, glam::Vec3, glam::Vec3)> = Vec::new();
            for (cooker_id, _team, _owner, _team_id, _team_instance, target_id, _cx, _cz) in
                &cookers
            {
                if !covered.contains(target_id) {
                    continue;
                }
                let Some(cooker) = self.objects.get(cooker_id) else {
                    continue;
                };
                let Some(target) = self.objects.get(target_id) else {
                    continue;
                };
                if !cooker.is_alive() || !target.is_alive() {
                    continue;
                }
                laser_links.push((
                    *cooker_id,
                    *target_id,
                    cooker.get_position(),
                    target.get_position(),
                ));
            }
            for (from_id, to_id, from, to) in laser_links {
                // Raise beam origin slightly for residual WEAPON02 bone height.
                let from_bone = glam::Vec3::new(from.x, from.y + 8.0, from.z);
                let to_aim = glam::Vec3::new(to.x, to.y + 5.0, to.z);
                let _ = self.spawn_weapon_laser_beam_object_with_effects(
                    HOST_MICROWAVE_LASER_NAME,
                    from_id,
                    Some(to_id),
                    from_bone,
                    to_aim,
                    presentation_effects,
                );
                self.weapon_lasers.push(ResidualWeaponLaser::with_bone(
                    HOST_MICROWAVE_LASER_NAME,
                    HOST_MICROWAVE_LASER_BONE,
                    from_id,
                    Some(to_id),
                    (from_bone.x, from_bone.y, from_bone.z),
                    (to_aim.x, to_aim.y, to_aim.z),
                    self.frame,
                ));
                self.microwaves.record_laser_beam();
            }
        }

        if new_grants > 0 {
            if let Some(pos) = first_grant_pos {
                self.queue_audio_event(
                    AudioEventRequest::new(MICROWAVE_DISABLE_AUDIO)
                        .with_position(pos)
                        .with_priority(140),
                );
            }
        }
        Ok(())
    }

    #[cfg(test)]
    /// C++ MicrowaveTankEmitterWeapon: DamageType MICROWAVE (Damage.h:63),
    /// PrimaryDamage 8, radius 100. TankArmor MICROWAVE is 0%; HumanArmor 100%.
    /// Not Unresistable — Crusaders/Battlemasters in the field take 0 HP.
    ///
    pub fn update_microwave_emitter_field(&mut self) -> generals_sim::GameLogicResult<()> {
        self.update_microwave_emitter_field_with_effects(
            &mut crate::game_logic::ScriptPresentationEffects::default(),
        )
    }

    pub(crate) fn update_microwave_emitter_field_with_effects(
        &mut self,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        use crate::game_logic::host_microwave::{
            HOST_MICROWAVE_EMITTER_DELAY_FRAMES, HOST_MICROWAVE_EMITTER_FX,
            HOST_MICROWAVE_EMITTER_RADIUS, MICROWAVE_DISABLE_AUDIO, in_microwave_range_2d,
            is_legal_microwave_emitter_target, is_microwave_tank, microwave_emitter_damage_at,
        };

        let frame = self.frame;
        // Pulse cadence residual (DelayBetweenShots 250ms → 8f).
        if frame % HOST_MICROWAVE_EMITTER_DELAY_FRAMES.max(1) != 0 {
            return Ok(());
        }

        let emitters: Vec<(ObjectId, Option<u32>, Option<u32>, String, f32, f32, f32)> = self
            .objects
            .registered()
            .filter_map(|(id, obj)| {
                if !obj.is_alive()
                    || !obj
                        .get_template()
                        .legacy_traits_for_name(&obj.template_name)
                        .map_or_else(
                            || is_microwave_tank(&obj.template_name),
                            |traits| traits.microwave_tank,
                        )
                {
                    return None;
                }
                if obj.status.under_construction || obj.construction_percent + 0.001 < 1.0 {
                    return None;
                }
                if obj.status.disabled_unmanned
                    || obj.status.disabled_hacked
                    || obj.status.disabled_emp
                    || obj.status.disabled_subdued
                {
                    return None;
                }
                let pos = obj.get_position();
                Some((
                    *id,
                    obj.owner_player_id,
                    obj.team_instance_id,
                    obj.team_instance_name.clone(),
                    pos.x,
                    pos.y,
                    pos.z,
                ))
            })
            .collect();
        if emitters.is_empty() {
            return Ok(());
        }

        let mut hits: Vec<(ObjectId, ObjectId, f32)> = Vec::new();
        for (eid, eowner, eteam_id, eteam_instance, ex, _ey, ez) in &emitters {
            for (tid, tobj) in self.objects.registered() {
                if tid == eid || !tobj.is_alive() {
                    continue;
                }
                let is_structure =
                    tobj.is_kind_of(KindOf::Structure) || tobj.object_type == ObjectType::Building;
                let airborne =
                    tobj.is_kind_of(KindOf::Aircraft) || tobj.object_type == ObjectType::Aircraft;
                let rel = GameLogic::object_relationship_from_identities(
                    &self.team_factory,
                    &self.players,
                    tobj.owner_player_id,
                    tobj.team_instance_id,
                    &tobj.team_instance_name,
                    *eowner,
                    *eteam_id,
                    eteam_instance,
                );
                let same_team = rel == Relationship::Allies;
                let neutral = rel == Relationship::Neutral;
                if !is_legal_microwave_emitter_target(
                    true,
                    airborne,
                    is_structure,
                    same_team,
                    neutral,
                ) {
                    continue;
                }
                let tpos = tobj.get_position();
                if !in_microwave_range_2d(
                    (*ex, *ez),
                    (tpos.x, tpos.z),
                    HOST_MICROWAVE_EMITTER_RADIUS,
                ) {
                    continue;
                }
                let dist = {
                    let dx = tpos.x - *ex;
                    let dz = tpos.z - *ez;
                    (dx * dx + dz * dz).sqrt()
                };
                let dmg = microwave_emitter_damage_at(dist);
                if dmg > 0.0 {
                    hits.push((*tid, *eid, dmg));
                }
            }
        }

        let mut applications = 0u32;
        let mut destroy_ids: Vec<(ObjectId, Option<Team>)> = Vec::new();
        let mut any_pos = None;
        for (tid, src, dmg) in hits {
            if let Some(o) = self.objects.get_mut(&tid) {
                if !o.is_alive() {
                    continue;
                }
                any_pos = Some(o.get_position());
                let receiving_damage_id = o.id;
                let killed = self.apply_residual_damage_owned_with_effects(
                    receiving_damage_id,
                    dmg,
                    Some(src),
                    crate::game_logic::combat::DamageType::Microwave,
                    crate::game_logic::host_usa_pilot::HostDeathType::from_host_damage_type(
                        crate::game_logic::combat::DamageType::Microwave,
                    ),
                    None,
                    presentation_effects,
                )?;
                let o = self
                    .objects
                    .get_mut(&receiving_damage_id)
                    .expect("bounded residual victim remains installed");
                applications = applications.saturating_add(1);
                if killed {
                    destroy_ids.push((tid, Some(o.team)));
                }
            }
        }
        if applications > 0 {
            self.microwaves.record_emitter_damage(applications);
            let _ = HOST_MICROWAVE_EMITTER_FX;
            if let Some(pos) = any_pos {
                self.queue_audio_event(
                    AudioEventRequest::new(MICROWAVE_DISABLE_AUDIO)
                        .with_position(pos)
                        .with_priority(100),
                );
            }
        }
        for (id, team) in destroy_ids {
            let _ = self.mark_object_for_destruction_with_effects(id, team, presentation_effects);
        }
        Ok(())
    }

    #[cfg(test)]
    /// Host China Propaganda / Speaker Tower residual: heal + weapon buff in radius.
    ///
    /// C++ PropagandaTowerBehavior on ChinaSpeakerTower ModuleTag_06:
    /// Radius=150, HealPercentEachSecond=2% (4% upgraded), ENTHUSIASTIC / SUBLIMINAL.
    /// Membership follows `m_scanDelayInFrames` (2000ms). Sold / disabled /
    /// double-contained sources `removeAllInfluence`; a single-contained vehicle
    /// source returns from doScan but keeps existing influence. ALLOW_ALLIES.
    /// SCORE + hasAnyDamageWeapon.
    /// Enclosed riders (`contained_by`) are not partition-registered
    /// (C++ OpenContain::addToContain → unRegisterObject); live snaps them
    /// to the hull so they must be excluded from the radius scan.
    /// Each tower dispatches scan removals, then its inside list in C++ order.
    /// Every changed condition synchronously restarts the receiving weapon clock;
    /// overlapping towers do not union their flags or erase each other's events.
    pub fn update_propaganda_tower_pulse(&mut self, dt: f32) -> generals_sim::GameLogicResult<()> {
        self.update_propaganda_tower_pulse_with_effects(
            dt,
            &mut crate::game_logic::ScriptPresentationEffects::default(),
        )
    }

    pub(crate) fn update_propaganda_tower_pulse_with_effects(
        &mut self,
        dt: f32,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        use crate::game_logic::host_propaganda::{
            PropagandaTowerRules, host_has_any_damage_weapon, in_propaganda_radius_2d,
            is_legal_propaganda_target, is_propaganda_score_kind, is_propaganda_tower,
            is_subliminal_upgrade_active, propaganda_applies_weapon_bonus,
            propaganda_double_contained, propaganda_scan_suppressed_in_container,
            should_play_propaganda_pulse_fx,
        };
        use game_engine::common::game_common::Relationship;

        if dt <= 0.0 {
            return Ok(());
        }

        struct TowerSnap {
            id: ObjectId,
            team: Team,
            x: f32,
            z: f32,
            upgraded: bool,
            rules: PropagandaTowerRules,
            owner: Option<u32>,
            stealthed: bool,
            detected: bool,
            contained_by: Option<ObjectId>,
            off_map: bool,
            inactive: bool,
            scan_suppressed: bool,
            clears_influence: bool,
        }

        let mut towers: Vec<TowerSnap> = Vec::new();
        for (id, obj) in self.objects.registered() {
            let tmpl = obj.get_template();
            let is_source = match tmpl.has_propaganda_tower_behavior {
                Some(has) => has,
                None => {
                    obj.authors_behavior_module("PropagandaTowerBehavior")
                        || (tmpl.receiving_object_definition.is_none()
                            && is_propaganda_tower(&obj.template_name))
                }
            };
            if !is_source {
                continue;
            }
            let container_nested = obj
                .contained_by
                .and_then(|cid| self.objects.get(&cid))
                .and_then(|c| c.contained_by)
                .is_some();
            let double_contained =
                propaganda_double_contained(obj.contained_by.is_some(), container_nested);
            let scan_suppressed = propaganda_scan_suppressed_in_container(
                obj.contained_by.is_some(),
                obj.is_kind_of(KindOf::Vehicle),
                obj.is_kind_of(KindOf::PortableStructure),
            );
            let inactive = !obj.is_alive()
                || obj.status.under_construction
                || obj.status.sold
                || obj.has_disabled_type_except_held()
                || double_contained;
            let overlord_style =
                obj.is_kind_of(KindOf::PortableStructure) || obj.authors_innate_propaganda_tower();
            let rules = obj
                .thing()
                .template
                .receiving_object_definition
                .as_deref()
                .and_then(|definition| {
                    definition.behavior_modules.iter().find(|module| {
                        module
                            .class_name
                            .eq_ignore_ascii_case("PropagandaTowerBehavior")
                    })
                })
                .map(PropagandaTowerRules::from_module)
                .unwrap_or_else(|| {
                    PropagandaTowerRules::fixture_residual(&obj.template_name, overlord_style)
                });
            let controlling = obj.owner_player_id.and_then(|pid| {
                self.players
                    .get(&pid)
                    .filter(|p| p.is_alive && p.team == obj.team)
            });
            // C++ Player::hasUpgradeComplete tests only m_upgradesCompleted;
            // sciences are not implicit upgrades. Retail subliminal messaging
            // is a PLAYER upgrade, so the controlling player's completed set is
            // the key. Object-upgrade keying remains a documented residual.
            let player_has_upgrade = !rules.upgrade_required.is_empty()
                && controlling.is_some_and(|p| {
                    p.completed_upgrades
                        .iter()
                        .any(|s| s == &rules.upgrade_required)
                });
            let upgraded = is_subliminal_upgrade_active(player_has_upgrade);
            let pos = obj.get_position();
            towers.push(TowerSnap {
                id: *id,
                team: obj.team,
                x: pos.x,
                z: pos.z,
                upgraded,
                rules,
                owner: obj.owner_player_id,
                stealthed: obj.status.stealthed,
                detected: obj.status.detected,
                contained_by: obj.contained_by,
                off_map: obj.status.off_map,
                inactive,
                scan_suppressed,
                clears_influence: obj.status.sold
                    || obj.has_disabled_type_except_held()
                    || double_contained,
            });
        }

        let frame = self.frame;
        let local_pid = self.local_player_id();
        let mut heal_ticks: u32 = 0;
        let mut buff_ticks: u32 = 0;
        for tower in &towers {
            if tower.inactive {
                // SOLD, non-HELD disabled, and double-contain call
                // removeAllInfluence. Under-construction and death merely
                // return; death influence is cleared by the onDie path.
                if tower.clears_influence {
                    self.remove_propaganda_tower_influence(tower.id);
                }
                continue;
            }
            if self
                .propaganda_scan
                .should_scan(tower.id, frame, tower.rules.scan_delay_frames)
            {
                // doScan plays its FX before membership removals.
                let container = tower.contained_by.and_then(|cid| self.objects.get(&cid));
                let do_fx = should_play_propaganda_pulse_fx(
                    local_pid.is_some() && local_pid == tower.owner,
                    tower.stealthed,
                    tower.detected,
                    tower.contained_by.is_some(),
                    container.is_some_and(|c| c.status.stealthed),
                    container.is_some_and(|c| c.status.detected),
                );
                if tower.scan_suppressed {
                    // doScan returns before FX/membership, but update still
                    // records the scan frame and existing influence persists.
                    self.propaganda_scan.mark_scanned(tower.id, frame);
                } else {
                    if do_fx {
                        let fx = if tower.upgraded {
                            tower.rules.upgraded_pulse_fx.as_str()
                        } else {
                            tower.rules.pulse_fx.as_str()
                        };
                        if !fx.is_empty() {
                            let _ = self.dispatch_fx_list_at_host_object_with_effects(
                                fx,
                                tower.id,
                                None,
                                presentation_effects,
                            );
                        }
                    }

                    let candidates = self.partition_manager.ids_in_radius_iterator_order(
                        tower.x,
                        tower.z,
                        tower.rules.radius,
                        |_| true,
                    );
                    let mut new_inside = Vec::new();
                    for raw in candidates {
                        let target_id = ObjectId(raw);
                        let Some(target) = self.objects.get(&target_id) else {
                            continue;
                        };
                        // Enclosed riders are not eligible partition scan members.
                        if target.contained_by.is_some() {
                            continue;
                        }
                        // PartitionFilterSameMapStatus: an off-map emitter cannot
                        // affect on-map objects, or vice versa.
                        if target.status.off_map != tower.off_map {
                            continue;
                        }
                        let is_ally = match (tower.owner, target.owner_player_id) {
                            (Some(a), Some(b)) => {
                                self.player_relationship(a, b) == Relationship::Allies
                            }
                            _ => tower.team == target.team && tower.team != Team::Neutral,
                        };
                        if !is_legal_propaganda_target(
                            target.is_kind_of(KindOf::Structure),
                            target.is_alive(),
                            is_ally,
                            target_id == tower.id && !tower.rules.affects_self,
                        ) {
                            continue;
                        }
                        let pos = target.get_position();
                        if in_propaganda_radius_2d(
                            (tower.x, tower.z),
                            (pos.x, pos.z),
                            tower.rules.radius,
                        ) {
                            new_inside.push(target_id);
                        }
                    }
                    // C++ prepends each partition result to newInsideList.
                    new_inside.reverse();
                    for index in 0..self.propaganda_scan.inside(tower.id).len() {
                        let target_id = self.propaganda_scan.inside(tower.id)[index];
                        if !new_inside.contains(&target_id) {
                            self.set_propaganda_weapon_conditions(target_id, false, false);
                        }
                    }
                    self.propaganda_scan.set_inside(tower.id, new_inside);
                    self.propaganda_scan.mark_scanned(tower.id, frame);
                }
            }

            // effectLogic grants ENTHUSIASTIC, then (only when upgraded)
            // SUBLIMINAL, then heals. A base tower never clears SUBLIMINAL.
            for index in 0..self.propaganda_scan.inside(tower.id).len() {
                let target_id = self.propaganda_scan.inside(tower.id)[index];
                let Some(target) = self.objects.get(&target_id) else {
                    continue;
                };
                if !target.is_alive()
                    || !is_propaganda_score_kind(
                        target.is_kind_of(KindOf::Score),
                        target.is_kind_of(KindOf::ScoreCreate),
                        target.is_kind_of(KindOf::ScoreDestroy),
                        target.is_kind_of(KindOf::MpCountForVictory),
                    )
                {
                    continue;
                }
                let unarmed_worker = target.is_kind_of(KindOf::Dozer)
                    || target.is_kind_of(KindOf::Worker)
                    || target.is_kind_of(KindOf::Harvester);
                let authored = target.thing().template.primary_weapon_name.is_some()
                    || target.thing().template.secondary_weapon_name.is_some()
                    || target.thing().template.tertiary_weapon_name.is_some();
                let bound_damage = [0u8, 1, 2]
                    .into_iter()
                    .any(|slot| target.weapon_slot(slot).is_some_and(|w| w.damage > 0.0));
                if propaganda_applies_weapon_bonus(host_has_any_damage_weapon(
                    bound_damage,
                    unarmed_worker,
                    authored,
                )) && self.set_propaganda_weapon_conditions(target_id, true, tower.upgraded)
                {
                    buff_ticks = buff_ticks.saturating_add(1);
                }
                // Preserve continuous healing and the sole-benefactor claim:
                // later towers cannot heal until the first claim expires.
                let heal = {
                    let Some(target) = self.objects.get_mut(&target_id) else {
                        continue;
                    };
                    let max_hp = target.health.maximum.max(target.max_health);
                    let percent = if tower.upgraded {
                        tower.rules.upgraded_heal_percent_per_second
                    } else {
                        tower.rules.heal_percent_per_second
                    };
                    let heal_amt = percent * max_hp * dt;
                    if !target.claim_healing_benefactor(
                        tower.id,
                        tower.rules.scan_delay_frames,
                        frame,
                    ) {
                        continue;
                    }
                    (heal_amt > 0.0 && target.health.current + 0.01 < target.health.maximum)
                        .then_some((heal_amt, target.health.current))
                };
                if let Some((heal_amt, before)) = heal {
                    let healed = self
                        .apply_owned_healing_with_effects(
                            target_id,
                            heal_amt,
                            Some(tower.id),
                            presentation_effects,
                        )?
                        .is_some()
                        && self
                            .objects
                            .get(&target_id)
                            .is_some_and(|target| target.health.current > before + 0.0001);
                    if healed {
                        heal_ticks = heal_ticks.saturating_add(1);
                    }
                }
            }
        }

        for _ in 0..heal_ticks {
            self.record_propaganda_residual_heal();
        }
        for _ in 0..buff_ticks {
            self.record_propaganda_residual_buff();
        }
        Ok(())
    }

    /// PropagandaTowerBehavior::onDie/onDelete/removeAllInfluence.
    pub(in crate::game_logic) fn remove_propaganda_tower_influence(&mut self, tower: ObjectId) {
        for target in self.propaganda_scan.take_tower(tower) {
            self.set_propaganda_weapon_conditions(target, false, false);
        }
    }

    fn set_propaganda_weapon_conditions(
        &mut self,
        target_id: ObjectId,
        giving: bool,
        upgraded: bool,
    ) -> bool {
        let mut changed = false;
        // effectLogic clears in the same order as it grants. Each bit change
        // is a separate WeaponSet callback, including unchanged numeric ROF.
        for subliminal in [false, true] {
            if giving && subliminal && !upgraded {
                continue;
            }
            let Some(target) = self.objects.get_mut(&target_id) else {
                break;
            };
            let bit = if subliminal {
                &mut target.weapon_bonus_subliminal
            } else {
                &mut target.weapon_bonus_enthusiastic
            };
            if *bit == giving {
                continue;
            }
            *bit = giving;
            self.notify_owned_weapon_bonus_change(target_id);
            changed = true;
        }
        changed
    }

    #[cfg(test)]
    /// Host USA Ambulance AutoHeal residual: heal damaged ally infantry + vehicles in radius.
    ///
    /// C++ AutoHealBehavior on AmericaVehicleMedic:
    /// - ModuleTag_22: HealingAmount=4, HealingDelay=1000ms, Radius=100, KindOf=INFANTRY.
    /// - ModuleTag_23: HealingAmount=5, HealingDelay=1000ms, Radius=100, KindOf=VEHICLE,
    ///   ForbiddenKindOf=AIRCRAFT, SkipSelfForHealing=Yes.
    /// Pulse every HealingDelay (not continuous HP/s). ALLOW_ALLIES (player relationship,
    /// leftover same-team fallback). Sole-benefactor lasts HealingDelay frames.
    pub fn update_ambulance_auto_heal(&mut self, dt: f32) -> generals_sim::GameLogicResult<()> {
        self.update_ambulance_auto_heal_with_effects(
            dt,
            &mut crate::game_logic::ScriptPresentationEffects::default(),
        )
    }

    pub(crate) fn update_ambulance_auto_heal_with_effects(
        &mut self,
        dt: f32,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        use crate::game_logic::host_heal::{
            AMBULANCE_HEAL_DELAY_FRAMES, AMBULANCE_INFANTRY_HEAL_AMOUNT,
            AMBULANCE_VEHICLE_HEAL_AMOUNT, HOST_AMBULANCE_HEAL_RADIUS, HostAmbulanceAutoHealData,
            ambulance_heal_is_ally, in_heal_radius_2d, is_ambulance_healer,
            is_legal_ambulance_infantry_heal_target, is_legal_ambulance_vehicle_heal_target,
        };
        use game_engine::common::game_common::Relationship;

        if dt <= 0.0 {
            return Ok(());
        }

        // Snapshot healers: alive ambulance/medic residual units.
        let healer_ids: Vec<ObjectId> = self
            .objects
            .registered()
            .filter_map(|(id, obj)| {
                if !obj.is_alive()
                    || !obj.get_template()
                        .legacy_traits_for_name(&obj.template_name)
                        .map_or_else(|| is_ambulance_healer(&obj.template_name), |traits| traits.ambulance_healer)
                {
                    return None;
                }
                // C++ GameLogic.cpp:3678 gates the module update:
                // `!dis.any() || dis ∩ getDisabledTypesToProcess()`, and
                // AutoHealBehavior.h:115 processes exactly DISABLED_HELD, so an
                // EMP'd / underpowered / hacked / paralyzed healer does not
                // tick its heal clocks unless it is also HELD.
                if obj.has_disabled_type() && !obj.status.disabled_held {
                    return None;
                }
                Some(*id)
            })
            .collect();

        if healer_ids.is_empty() {
            return Ok(());
        }

        // C++ AutoHealBehavior.cpp:94-104: each module instance randomizes its
        // first wake frame at construction so ambulances do not pulse in
        // lockstep, then sleeps HealingDelay per module (AutoHealBehavior.cpp:269).
        // Clocks tick whether or not any candidate is in range — the module
        // update runs regardless of scan results.
        let mut due_healers: Vec<(ObjectId, Team, Option<u32>, f32, f32, bool, bool)> =
            Vec::with_capacity(healer_ids.len());
        for healer_id in healer_ids {
            if self
                .objects
                .get(&healer_id)
                .is_some_and(|obj| obj.ambulance_auto_heal.is_none())
            {
                let hi = AMBULANCE_HEAL_DELAY_FRAMES as i32;
                let infantry_frames = self.logic_random.next_int(1, hi);
                let vehicle_frames = self.logic_random.next_int(1, hi);
                if let Some(obj) = self.objects.get_mut(&healer_id) {
                    obj.ambulance_auto_heal =
                        Some(HostAmbulanceAutoHealData::new_randomized(
                            infantry_frames,
                            vehicle_frames,
                        ));
                }
            }
            let Some(obj) = self.objects.get_mut(&healer_id) else {
                continue;
            };
            let (infantry_due, vehicle_due) = match obj.ambulance_auto_heal.as_mut() {
                Some(clocks) => clocks.tick(dt),
                None => (false, false),
            };
            if !infantry_due && !vehicle_due {
                continue;
            }
            let pos = obj.get_position();
            due_healers.push((
                healer_id,
                obj.team,
                obj.owner_player_id,
                pos.x,
                pos.z,
                infantry_due,
                vehicle_due,
            ));
        }

        if due_healers.is_empty() {
            return Ok(());
        }

        // Snapshot damaged candidates: infantry (ModuleTag_22) or ground vehicles (ModuleTag_23).
        // C++ AutoHealBehavior.cpp:222-248 scans the partition manager; enclosed
        // riders are unregistered while contained (OpenContain.cpp:231-237) and
        // PartitionFilterSameMapStatus excludes off-map objects, so neither is
        // reachable by the radius scan.
        let candidates: Vec<(ObjectId, Team, Option<u32>, f32, f32, bool, bool, bool)> = self
            .objects
            .registered()
            .filter_map(|(id, obj)| {
                if !obj.is_alive() {
                    return None;
                }
                if obj.contained_by.is_some() || obj.status.off_map {
                    return None;
                }
                let is_infantry = obj.is_kind_of(KindOf::Infantry);
                let is_vehicle =
                    obj.is_kind_of(KindOf::Vehicle) || obj.object_type == ObjectType::Vehicle;
                let is_aircraft = obj.is_kind_of(KindOf::Aircraft)
                    || obj.object_type == ObjectType::Aircraft
                    || obj.status.airborne_target;
                if !is_infantry && !(is_vehicle && !is_aircraft) {
                    return None;
                }
                let damaged = obj.health.current + 0.01 < obj.health.maximum;
                if !damaged {
                    return None;
                }
                let pos = obj.get_position();
                Some((
                    *id,
                    obj.team,
                    obj.owner_player_id,
                    pos.x,
                    pos.z,
                    is_infantry,
                    is_vehicle,
                    is_aircraft,
                ))
            })
            .collect();

        if candidates.is_empty() {
            return Ok(());
        }

        let now = self.frame as u32;
        let mut heal_ticks: u32 = 0;
        for (healer_id, healer_team, healer_owner, hx, hz, infantry_due, vehicle_due) in &due_healers
        {
            for (
                target_id,
                target_team,
                target_owner,
                tx,
                tz,
                is_infantry,
                is_vehicle,
                is_aircraft,
            ) in &candidates
            {
                // Each module pulses on its own clock: ModuleTag_22 heals
                // infantry, ModuleTag_23 heals ground vehicles.
                let module_due = if *is_infantry { *infantry_due } else { *vehicle_due };
                if !module_due {
                    continue;
                }
                let same_team = *healer_team == *target_team;
                let player_allies = match (healer_owner, target_owner) {
                    (Some(a), Some(b)) => {
                        Some(self.player_relationship(*a, *b) == Relationship::Allies)
                    }
                    _ => None,
                };
                let allies = ambulance_heal_is_ally(same_team, player_allies);
                let is_self = *healer_id == *target_id;
                let legal = if *is_infantry {
                    is_legal_ambulance_infantry_heal_target(true, true, true, allies, is_self)
                } else {
                    is_legal_ambulance_vehicle_heal_target(
                        *is_vehicle,
                        *is_aircraft,
                        true,
                        true,
                        allies,
                        is_self,
                    )
                };
                if !legal {
                    continue;
                }
                if !in_heal_radius_2d((*hx, *hz), (*tx, *tz), HOST_AMBULANCE_HEAL_RADIUS) {
                    continue;
                }
                let amount = if *is_infantry {
                    AMBULANCE_INFANTRY_HEAL_AMOUNT
                } else {
                    AMBULANCE_VEHICLE_HEAL_AMOUNT
                };
                if amount <= 0.0 {
                    continue;
                }
                if self
                    .objects
                    .get(target_id)
                    .is_some_and(|target| target.is_alive())
                    && self.attempt_owned_healing_from_sole_benefactor_with_effects(
                        *target_id,
                        amount,
                        *healer_id,
                        AMBULANCE_HEAL_DELAY_FRAMES,
                        now,
                        presentation_effects,
                    )?
                {
                    heal_ticks = heal_ticks.saturating_add(1);
                }
            }
        }

        for _ in 0..heal_ticks {
            self.record_ambulance_residual_heal();
        }
        Ok(())
    }

    #[cfg(test)]
    /// Host leftover DefaultAutoHealBehavior: trainable units self-heal after StartHealingDelay.
    /// HELD / garrisoned units still pulse (C++ DISABLED_HELD).
    pub fn update_default_auto_heal(&mut self) -> generals_sim::GameLogicResult<()> {
        self.update_default_auto_heal_with_effects(
            &mut crate::game_logic::ScriptPresentationEffects::default(),
        )
    }

    pub(crate) fn update_default_auto_heal_with_effects(
        &mut self,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        let frame = self.frame as u32;
        let ids: Vec<ObjectId> = self
            .objects
            .registered()
            // CPP AutoHealBehavior::update uses the explicit dead flag, not
            // an inferred health predicate (construction can start at zero HP).
            .filter(|(_, o)| {
                !o.status.effectively_dead
                    && o.default_auto_heal.is_some()
                    // C++ GameLogic.cpp:3678 + AutoHealBehavior.h:115: the module
                    // update runs only when no disabled type is set or HELD is
                    // among them; a disabled (EMP / underpowered / hacked /
                    // paralyzed / subdued) unit does not self-heal.
                    && (!o.has_disabled_type() || o.status.disabled_held)
            })
            .map(|(id, _)| *id)
            .collect();
        for id in ids {
            let amount = {
                let Some(obj) = self.objects.get_mut(&id) else {
                    continue;
                };
                // C++ Object::onVeterancyLevelChanged → updateUpgradeModules →
                // UpgradeMux::attemptUpgrade: the module is TriggeredBy
                // Upgrade_Veterancy_ELITE + Upgrade_Veterancy_HEROIC, so reaching
                // elite/heroic rank activates it (upgradeImplementation wakes with
                // UPDATE_SLEEP_NONE). Retail demotion paths go through the explicit
                // undoUpgrade hook (unmanned enter); a module reset that way stays
                // inactive here because the rider-change reset drops the rank below
                // elite in the same breath, and reactivation requires a fresh
                // promotion — exactly the retail re-evaluation outcome.
                let veterancy = obj.experience.level;
                // CPP AutoHealBehavior::update reads the receiving Body values,
                // including small/zero maxima; no bootstrap estimate belongs here.
                // Reads hoist above the module loan: the ledger facade borrows
                // the whole object through Deref.
                let health_current = obj.health.current;
                let health_maximum = obj.health.maximum;
                let Some(ah) = obj.default_auto_heal.as_mut() else {
                    continue;
                };
                if !ah.upgrade_active
                    && matches!(
                        veterancy,
                        crate::game_logic::VeterancyLevel::Elite
                            | crate::game_logic::VeterancyLevel::Heroic
                    )
                {
                    ah.activate(frame);
                }
                ah.prepare_heal_amount(frame, health_current, health_maximum)
            };
            if amount > 0.0 {
                // Radius-zero pulseHealObject uses the healer itself as source.
                // Release the module loan before the real synchronous callbacks.
                self.apply_owned_healing_with_effects(
                    id,
                    amount,
                    Some(id),
                    presentation_effects,
                )?;
                if let Some(ah) = self
                    .objects
                    .get_mut(&id)
                    .and_then(|o| o.default_auto_heal.as_mut())
                {
                    ah.complete_heal_pulse(self.frame);
                }
            }
        }
        Ok(())
    }

    // -----------------------------------------------------------------------
    // Hero special-ability residual (snipe / timed C4 / cash hack)
    // Fail-closed: not full SpecialAbilityUpdate preparation / flee / upgrade matrix.
    // -----------------------------------------------------------------------

    /// Host hero special-ability residual registry (honesty counters).
    pub fn hero_abilities(
        &self,
    ) -> &crate::game_logic::host_hero_abilities::HostHeroAbilityRegistry {
        &self.hero_abilities
    }

    /// Restore leftover SpecialAbilityUpdate channels after load.
    pub fn hero_abilities_mut(
        &mut self,
    ) -> &mut crate::game_logic::host_hero_abilities::HostHeroAbilityRegistry {
        &mut self.hero_abilities
    }

    /// Host black market residual registry (deposits + honesty).
    pub fn black_markets(&self) -> &crate::game_logic::host_black_market::HostBlackMarketRegistry {
        &self.black_markets
    }

    /// Host oil derrick residual registry (deposits + capture bonus + honesty).
    pub fn oil_derricks(&self) -> &crate::game_logic::host_oil_derrick::HostOilDerrickRegistry {
        &self.oil_derricks
    }

    /// Host hacker income residual registry (deposits + honesty).
    pub fn hacker_income(
        &self,
    ) -> &crate::game_logic::host_hacker_income::HostHackerIncomeRegistry {
        &self.hacker_income
    }

    /// Host Supply Drop Zone residual registry (drops + honesty).
    pub fn supply_drop_zones(
        &self,
    ) -> &crate::game_logic::host_supply_drop_zone::HostSupplyDropZoneRegistry {
        &self.supply_drop_zones
    }

    /// Host CommandCenter / RadarVan radar residual registry.
    pub fn host_radar(&self) -> &crate::game_logic::host_radar::HostRadarRegistry {
        &self.host_radar
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game_logic::{Player, ThingTemplate};

    fn gps_module() -> crate::game_logic::object::StealthUpdateData {
        crate::game_logic::object::StealthUpdateData {
            stealth_delay_frames: 60,
            innate_stealth: false,
            granted_by_special_power: true,
            ..Default::default()
        }
    }

    fn insert_speaker_and_infantry(logic: &mut GameLogic) {
        let mut tower_tpl = ThingTemplate::new("ChinaSpeakerTower");
        tower_tpl
            .add_kind_of(KindOf::Structure)
            .add_kind_of(KindOf::Selectable)
            .set_health(300.0)
            .set_cost(500, 0);
        logic
            .templates
            .insert("ChinaSpeakerTower".to_string(), tower_tpl);

        // PropagandaTowerBehavior.cpp:280 grants ENTHUSIASTIC only when
        // hasAnyDamageWeapon(), so the buffed infantry carries a real weapon.
        let mut inf = ThingTemplate::new("TestInfantry");
        inf.set_primary_weapon_name(crate::game_logic::weapon_bootstrap::RANGER_PRIMARY_WEAPON);
        inf.add_kind_of(KindOf::Infantry)
            .add_kind_of(KindOf::Selectable)
            .add_kind_of(KindOf::Attackable)
            .add_kind_of(KindOf::Score)
            .set_health(80.0)
            .set_cost(0, 0);
        logic.templates.insert("TestInfantry".to_string(), inf);
    }

    fn propaganda_clock_world() -> (GameLogic, [ObjectId; 2], Vec<ObjectId>) {
        let mut game = GameLogic::new();
        // No numerical ROF bonus: each genuine bit transition must still draw.
        game.admit_weapon_bonus_entries(&[]);
        let mut rule = generals_sim::weapon::WeaponDefinition::new("PropagandaClockGun".into());
        rule.primary_damage = 1.0;
        rule.attack_range = 1000.0;
        rule.min_delay_between_shots = 600;
        rule.max_delay_between_shots = 900;
        rule.clip_size = 0;
        rule.projectile_name = "NONE".into();
        game.admit_receiving_weapon_snapshot(vec![(rule.name.clone(), rule)])
            .unwrap();
        // Receiving admission is authoritative for every spawned object; a
        // synthetic host template cannot supply a missing tower definition.
        // Author the behavior as well as the body so production discovers the
        // source by module, not the legacy ChinaSpeakerTower name fallback.
        game.admit_receiving_module_content(
            crate::assets::ReceivingObjectContent::from_sources([(
                "propaganda-clock.ini".into(),
                "Object PropagandaClockActor\nKindOf = INFANTRY CAN_ATTACK SCORE\n\
                 WeaponSet\nConditions = None\nWeapon = PRIMARY PropagandaClockGun\nEnd\n\
                 Body = ActiveBody BodyTag\nMaxHealth = 100\nInitialHealth = 100\nEnd\n\
                 Behavior = AIUpdateInterface AI\nEnd\nEnd\n\
                 Object ChinaSpeakerTower\nKindOf = STRUCTURE SELECTABLE\n\
                 Body = ActiveBody BodyTag\nMaxHealth = 300\nInitialHealth = 300\nEnd\n\
                 Behavior = PropagandaTowerBehavior Tower\nRadius = 150\n\
                 DelayBetweenUpdates = 2000\nHealPercentEachSecond = 2%\n\
                 UpgradedHealPercentEachSecond = 4%\n\
                 UpgradeRequired = Upgrade_ChinaSubliminalMessaging\nEnd\nEnd\n"
                    .into(),
            )])
            .unwrap(),
        )
        .unwrap();
        for id in [1, 2] {
            let mut player = Player::new(id, Team::China, "TowerOwner", id == 1);
            player.alliance_team = 1;
            player.add_completed_upgrade(
                crate::game_logic::host_propaganda::UPGRADE_CHINA_SUBLIMINAL_MESSAGING,
            );
            game.add_player(player);
        }
        let mut enemy = Player::new(3, Team::USA, "Enemy", false);
        enemy.alliance_team = 3;
        game.add_player(enemy);
        for owner in [1, 2] {
            game.create_object_for_player("ChinaSpeakerTower", owner, Vec3::ZERO)
                .unwrap();
        }
        let towers: Vec<_> = game
            .objects
            .registered()
            .filter(|(_, object)| object.template_name == "ChinaSpeakerTower")
            .map(|(id, _)| *id)
            .collect();
        let mut recipients = Vec::new();
        for x in [10.0, 20.0] {
            recipients.push(
                game.create_object_for_player("PropagandaClockActor", 1, Vec3::new(x, 0.0, 0.0))
                    .unwrap(),
            );
        }
        let enemy = game
            .create_object_for_player("PropagandaClockActor", 3, Vec3::new(400.0, 0.0, 0.0))
            .unwrap();
        game.frame = 60;
        for &recipient in &recipients {
            assert!(game.fire_owned_passive_weapon(recipient, enemy, 0, Vec3::ZERO));
            game.host_object_mut(recipient).unwrap().health.current = 40.0;
        }
        game.update_owned_partition_with_effects(&mut Default::default())
            .unwrap();
        // Lock the source contract: doScan prepends its partition iterator.
        let mut inside: Vec<_> = game
            .partition_manager
            .ids_in_radius_iterator_order(0.0, 0.0, 150.0, |id| recipients.contains(&ObjectId(id)))
            .into_iter()
            .map(ObjectId)
            .collect();
        inside.reverse();
        assert_eq!(inside.len(), 2);
        game.logic_random.seed_random(0x51A7);
        (game, [towers[0], towers[1]], inside)
    }

    fn assert_propaganda_clock_events(
        game: &GameLogic,
        random: &game_engine::common::random_value::SessionRandom,
        inside: &[ObjectId],
        callbacks_per_target: usize,
    ) {
        for &id in inside {
            let mut deadline = 0;
            for _ in 0..callbacks_per_target {
                deadline = game.frame + random.next_int(600, 900) as u32;
            }
            let weapon = game.host_object(id).unwrap().weapon_slot(0).unwrap();
            assert_eq!(weapon.next_fire_frame, deadline);
            assert_eq!(weapon.reload_started_frame, game.frame);
            assert_eq!(weapon.last_bonus_rof, 1.0);
        }
        assert_eq!(game.logic_random.seed_words(), random.seed_words());
    }

    #[test]
    fn propaganda_clock_enthusiastic_callback_precedes_subliminal_callback() {
        let (mut game, _, inside) = propaganda_clock_world();
        game.admit_weapon_bonus_entries(&[
            game_engine::common::ini::ini_game_data::WeaponBonusEntry {
                condition: "ENTHUSIASTIC".into(),
                field: "RATE_OF_FIRE".into(),
                value: 10000.0,
            },
        ]);
        let expected = game_engine::common::random_value::SessionRandom::from_state(
            game.logic_random.snapshot(),
        );
        game.update_propaganda_tower_pulse(1.0 / 30.0).unwrap();
        for &id in &inside {
            // ENTHUSIASTIC's first restart floors the delay to zero. The
            // subsequent SUBLIMINAL callback now sees READY and must not draw.
            // Reversing the conditions would consume two draws per recipient.
            expected.next_int(600, 900);
            let target = game.host_object(id).unwrap();
            assert!(target.weapon_bonus_enthusiastic && target.weapon_bonus_subliminal);
            let weapon = target.weapon_slot(0).unwrap();
            assert_eq!(weapon.next_fire_frame, game.frame);
            assert_eq!(weapon.reload_started_frame, game.frame);
        }
        assert_eq!(game.logic_random.seed_words(), expected.seed_words());
    }

    #[test]
    fn propaganda_clock_dispatches_each_bit_in_inside_order_without_numeric_rof_change() {
        let (mut game, _, inside) = propaganda_clock_world();
        let expected = game_engine::common::random_value::SessionRandom::from_state(
            game.logic_random.snapshot(),
        );
        game.update_propaganda_tower_pulse(1.0 / 30.0).unwrap();
        assert_propaganda_clock_events(&game, &expected, &inside, 2);
        for &id in &inside {
            let target = game.host_object(id).unwrap();
            assert!(target.weapon_bonus_enthusiastic && target.weapon_bonus_subliminal);
            // Two towers still deliver only the first benefactor's one tick.
            assert!((target.health.current - (40.0 + 4.0 / 30.0)).abs() < 0.0001);
        }
        let deadlines: Vec<_> = inside
            .iter()
            .map(|id| {
                game.host_object(*id)
                    .unwrap()
                    .weapon_slot(0)
                    .unwrap()
                    .next_fire_frame
            })
            .collect();
        game.frame += 1;
        game.update_propaganda_tower_pulse(1.0 / 30.0).unwrap();
        assert_eq!(game.logic_random.seed_words(), expected.seed_words());
        for (&id, deadline) in inside.iter().zip(deadlines) {
            assert_eq!(
                game.host_object(id)
                    .unwrap()
                    .weapon_slot(0)
                    .unwrap()
                    .next_fire_frame,
                deadline
            );
        }
    }

    #[test]
    fn propaganda_clock_preserves_overlapping_tower_remove_then_regrant_order() {
        for leaving_index in [0, 1] {
            for disabled in [false, true] {
                let (mut game, towers, inside) = propaganda_clock_world();
                game.update_propaganda_tower_pulse(1.0 / 30.0).unwrap();
                game.frame += 60;
                if disabled {
                    game.host_object_mut(towers[leaving_index])
                        .unwrap()
                        .status
                        .disabled_emp = true;
                } else {
                    game.set_fixture_object_position(
                        towers[leaving_index],
                        Vec3::new(1000.0, 0.0, 0.0),
                    );
                }
                let expected = game_engine::common::random_value::SessionRandom::from_state(
                    game.logic_random.snapshot(),
                );
                // C++ removes the entire first list before the next tower
                // grants. Consume removal draws in target order first.
                if leaving_index == 0 {
                    for _ in &inside {
                        expected.next_int(600, 900);
                        expected.next_int(600, 900);
                    }
                }
                game.update_propaganda_tower_pulse(1.0 / 30.0).unwrap();
                assert_propaganda_clock_events(&game, &expected, &inside, 2);
                for &id in &inside {
                    let target = game.host_object(id).unwrap();
                    assert_eq!(target.weapon_bonus_enthusiastic, leaving_index == 0);
                    assert_eq!(target.weapon_bonus_subliminal, leaving_index == 0);
                }
                // A later surviving tower will regrant next tick, not via a
                // coverage union at the end of this tick.
                if leaving_index == 1 {
                    game.frame += 1;
                    game.update_propaganda_tower_pulse(1.0 / 30.0).unwrap();
                    assert_propaganda_clock_events(&game, &expected, &inside, 2);
                }
            }
        }
    }

    #[test]
    fn propaganda_clock_delete_clears_immediately_even_with_another_tower_covering() {
        let (mut game, towers, inside) = propaganda_clock_world();
        game.update_propaganda_tower_pulse(1.0 / 30.0).unwrap();
        game.frame += 1;
        let expected = game_engine::common::random_value::SessionRandom::from_state(
            game.logic_random.snapshot(),
        );
        game.destroy_object(towers[0]).unwrap();
        assert_propaganda_clock_events(&game, &expected, &inside, 2);
        for &id in &inside {
            let target = game.host_object(id).unwrap();
            assert!(!target.weapon_bonus_enthusiastic && !target.weapon_bonus_subliminal);
        }
        assert!(game.propaganda_scan.inside(towers[0]).is_empty());
        game.destroy_object(towers[0]).unwrap();
        assert_eq!(game.logic_random.seed_words(), expected.seed_words());
        game.update_propaganda_tower_pulse(1.0 / 30.0).unwrap();
        assert_propaganda_clock_events(&game, &expected, &inside, 2);
    }

    #[test]
    fn propaganda_clock_base_tower_does_not_clear_an_existing_subliminal_bit() {
        let (mut game, towers, inside) = propaganda_clock_world();
        game.update_propaganda_tower_pulse(1.0 / 30.0).unwrap();
        for tower in towers {
            let owner = game.host_object(tower).unwrap().owner_player_id.unwrap();
            game.get_player_mut(owner)
                .unwrap()
                .completed_upgrades
                .clear();
            game.get_player_mut(owner)
                .unwrap()
                .unlocked_sciences
                .clear();
        }
        let before = game.logic_random.seed_words();
        game.frame += 1;
        game.update_propaganda_tower_pulse(1.0 / 30.0).unwrap();
        for &id in &inside {
            assert!(game.host_object(id).unwrap().weapon_bonus_subliminal);
        }
        assert_eq!(game.logic_random.seed_words(), before);
    }

    /// C++ PropagandaTowerBehavior.cpp:177-188 — EMP/underpowered (not HELD)
    /// stops the pulse and removeAllInfluence clears ENTHUSIASTIC.
    #[test]
    fn propaganda_pulse_skips_disabled_except_held_and_removes_influence() {
        let mut health_events = crate::game_logic::HostHealthEvents::default();
        let mut logic = GameLogic::new();
        insert_speaker_and_infantry(&mut logic);

        let tower_id = logic
            .create_object("ChinaSpeakerTower", Team::China, Vec3::new(0.0, 0.0, 0.0))
            .expect("tower");
        let unit_id = logic
            .create_object("TestInfantry", Team::China, Vec3::new(20.0, 0.0, 0.0))
            .expect("unit");
        {
            let unit = logic.host_object_mut(unit_id).expect("unit");
            let _ = unit.take_damage(40.0, 0, &mut health_events);
        }

        logic.frame = 60;
        logic
            .update_owned_partition_with_effects(&mut Default::default())
            .unwrap();
        logic.update_propaganda_tower_pulse(1.0 / 30.0).unwrap();
        {
            let unit = logic.host_object(unit_id).expect("unit");
            assert!(
                unit.weapon_bonus_enthusiastic,
                "enabled tower must grant ENTHUSIASTIC"
            );
        }
        let hp_after_pulse = logic.host_object(unit_id).expect("unit").health.current;

        {
            let tower = logic.host_object_mut(tower_id).expect("tower");
            tower.set_status_disabled_emp(true);
            assert!(tower.is_disabled());
        }
        logic
            .update_owned_partition_with_effects(&mut Default::default())
            .unwrap();
        logic.update_propaganda_tower_pulse(1.0 / 30.0).unwrap();
        {
            let unit = logic.host_object(unit_id).expect("unit");
            assert!(
                !unit.weapon_bonus_enthusiastic,
                "disabled tower must removeAllInfluence (clear ENTHUSIASTIC)"
            );
            assert!(!unit.weapon_bonus_subliminal);
            assert!(
                (unit.health.current - hp_after_pulse).abs() < 0.01,
                "disabled tower must not keep healing"
            );
        }

        // HELD-only (contained) is not is_disabled — pulse continues.
        {
            let tower = logic.host_object_mut(tower_id).expect("tower");
            tower.set_status_disabled_emp(false);
            tower.contained_by = Some(ObjectId(99));
            assert!(!tower.is_disabled());
        }
        logic
            .update_owned_partition_with_effects(&mut Default::default())
            .unwrap();
        logic.update_propaganda_tower_pulse(1.0 / 30.0).unwrap();
        {
            let unit = logic.host_object(unit_id).expect("unit");
            assert!(
                unit.weapon_bonus_enthusiastic,
                "HELD-only tower must keep pulsing (C++ DISABLED_HELD exception)"
            );
        }
    }

    /// C++ PropagandaTowerBehavior.cpp:168-171 — OBJECT_STATUS_SOLD strips
    /// influence immediately, even while the sell animation is still playing.
    #[test]
    fn propaganda_pulse_skips_sold_tower_and_removes_influence() {
        let mut health_events = crate::game_logic::HostHealthEvents::default();
        let mut logic = GameLogic::new();
        insert_speaker_and_infantry(&mut logic);

        let tower_id = logic
            .create_object("ChinaSpeakerTower", Team::China, Vec3::new(0.0, 0.0, 0.0))
            .expect("tower");
        let unit_id = logic
            .create_object("TestInfantry", Team::China, Vec3::new(20.0, 0.0, 0.0))
            .expect("unit");
        {
            let unit = logic.host_object_mut(unit_id).expect("unit");
            let _ = unit.take_damage(40.0, 0, &mut health_events);
        }

        logic.frame = 60;
        logic
            .update_owned_partition_with_effects(&mut Default::default())
            .unwrap();
        logic.update_propaganda_tower_pulse(1.0 / 30.0).unwrap();
        {
            let unit = logic.host_object(unit_id).expect("unit");
            assert!(
                unit.weapon_bonus_enthusiastic,
                "enabled tower must grant ENTHUSIASTIC"
            );
        }
        let hp_after_pulse = logic.host_object(unit_id).expect("unit").health.current;

        {
            let tower = logic.host_object_mut(tower_id).expect("tower");
            tower.set_status_sold(true);
            assert!(tower.is_alive(), "sold tower is still alive during sell");
        }
        logic
            .update_owned_partition_with_effects(&mut Default::default())
            .unwrap();
        logic.update_propaganda_tower_pulse(1.0 / 30.0).unwrap();
        {
            let unit = logic.host_object(unit_id).expect("unit");
            assert!(
                !unit.weapon_bonus_enthusiastic,
                "sold tower must removeAllInfluence (clear ENTHUSIASTIC)"
            );
            assert!(!unit.weapon_bonus_subliminal);
            assert!(
                (unit.health.current - hp_after_pulse).abs() < 0.01,
                "sold tower must not keep healing"
            );
        }
    }

    #[test]
    fn listening_outpost_is_not_a_propaganda_heal_aura() {
        let mut health_events = crate::game_logic::HostHealthEvents::default();
        let mut logic = GameLogic::new();
        insert_speaker_and_infantry(&mut logic);
        let mut outpost = ThingTemplate::new("ChinaVehicleListeningOutpost");
        outpost
            .add_kind_of(KindOf::Vehicle)
            .add_kind_of(KindOf::Selectable)
            .set_health(200.0);
        logic
            .templates
            .insert("ChinaVehicleListeningOutpost".into(), outpost);
        let _out = logic
            .create_object(
                "ChinaVehicleListeningOutpost",
                Team::China,
                Vec3::new(0.0, 0.0, 0.0),
            )
            .expect("outpost");
        let unit_id = logic
            .create_object("TestInfantry", Team::China, Vec3::new(20.0, 0.0, 0.0))
            .expect("unit");
        {
            let unit = logic.host_object_mut(unit_id).expect("unit");
            let _ = unit.take_damage(40.0, 0, &mut health_events);
        }
        let before = logic.host_object(unit_id).expect("unit").health.current;
        logic.frame = 60;
        logic
            .update_owned_partition_with_effects(&mut Default::default())
            .unwrap();
        logic.update_propaganda_tower_pulse(1.0 / 30.0).unwrap();
        let unit = logic.host_object(unit_id).expect("unit");
        assert!(!unit.weapon_bonus_enthusiastic);
        assert!((unit.health.current - before).abs() < 0.01);
    }

    #[test]
    fn propaganda_scan_delay_lags_enter_and_leave() {
        let mut logic = GameLogic::new();
        insert_speaker_and_infantry(&mut logic);
        let _tower = logic
            .create_object("ChinaSpeakerTower", Team::China, Vec3::new(0.0, 0.0, 0.0))
            .expect("tower");
        let unit_id = logic
            .create_object("TestInfantry", Team::China, Vec3::new(250.0, 0.0, 0.0))
            .expect("unit");
        logic.frame = 60;
        logic
            .update_owned_partition_with_effects(&mut Default::default())
            .unwrap();
        logic.update_propaganda_tower_pulse(1.0 / 30.0).unwrap();
        assert!(
            !logic
                .host_object(unit_id)
                .unwrap()
                .weapon_bonus_enthusiastic
        );

        logic.set_fixture_object_position(unit_id, Vec3::new(20.0, 0.0, 0.0));
        logic
            .update_owned_partition_with_effects(&mut Default::default())
            .unwrap();
        logic.update_propaganda_tower_pulse(1.0 / 30.0).unwrap();
        assert!(
            !logic
                .host_object(unit_id)
                .unwrap()
                .weapon_bonus_enthusiastic,
            "enter waits for next 2s scan"
        );

        logic.frame +=
            crate::game_logic::host_propaganda::HOST_PROPAGANDA_DELAY_BETWEEN_UPDATES_FRAMES;
        logic
            .update_owned_partition_with_effects(&mut Default::default())
            .unwrap();
        logic.update_propaganda_tower_pulse(1.0 / 30.0).unwrap();
        assert!(
            logic
                .host_object(unit_id)
                .unwrap()
                .weapon_bonus_enthusiastic
        );

        logic.set_fixture_object_position(unit_id, Vec3::new(300.0, 0.0, 0.0));
        logic
            .update_owned_partition_with_effects(&mut Default::default())
            .unwrap();
        logic.update_propaganda_tower_pulse(1.0 / 30.0).unwrap();
        assert!(
            logic
                .host_object(unit_id)
                .unwrap()
                .weapon_bonus_enthusiastic,
            "leave keeps buff until next scan"
        );
        logic.frame +=
            crate::game_logic::host_propaganda::HOST_PROPAGANDA_DELAY_BETWEEN_UPDATES_FRAMES;
        logic
            .update_owned_partition_with_effects(&mut Default::default())
            .unwrap();
        logic.update_propaganda_tower_pulse(1.0 / 30.0).unwrap();
        assert!(
            !logic
                .host_object(unit_id)
                .unwrap()
                .weapon_bonus_enthusiastic
        );
    }

    #[test]
    fn emperor_in_helix_does_not_pulse() {
        let mut health_events = crate::game_logic::HostHealthEvents::default();
        let mut logic = GameLogic::new();
        insert_speaker_and_infantry(&mut logic);
        let mut emp = ThingTemplate::new("Tank_ChinaTankEmperor");
        emp.add_kind_of(KindOf::Vehicle)
            .add_kind_of(KindOf::Attackable)
            .set_health(1100.0);
        logic.templates.insert("Tank_ChinaTankEmperor".into(), emp);
        let mut helix = ThingTemplate::new("ChinaVehicleHelix");
        helix.add_kind_of(KindOf::Vehicle).set_health(300.0);
        logic.templates.insert("ChinaVehicleHelix".into(), helix);

        let helix_id = logic
            .create_object("ChinaVehicleHelix", Team::China, Vec3::new(0.0, 0.0, 0.0))
            .expect("helix");
        let emp_id = logic
            .create_object(
                "Tank_ChinaTankEmperor",
                Team::China,
                Vec3::new(0.0, 0.0, 0.0),
            )
            .expect("emperor");
        logic.host_object_mut(emp_id).unwrap().contained_by = Some(helix_id);
        let unit_id = logic
            .create_object("TestInfantry", Team::China, Vec3::new(15.0, 0.0, 0.0))
            .expect("unit");
        {
            let unit = logic.host_object_mut(unit_id).unwrap();
            let _ = unit.take_damage(30.0, 0, &mut health_events);
        }
        let before = logic.host_object(unit_id).unwrap().health.current;
        logic.frame = 60;
        logic
            .update_owned_partition_with_effects(&mut Default::default())
            .unwrap();
        logic.update_propaganda_tower_pulse(1.0 / 30.0).unwrap();
        let unit = logic.host_object(unit_id).unwrap();
        assert!(!unit.weapon_bonus_enthusiastic);
        assert!((unit.health.current - before).abs() < 0.01);
    }

    /// PropagandaTowerBehavior.cpp:413-437 returns from doScan for a carried
    /// vehicle source before FX/membership. Unlike the double-contain branch
    /// at lines 190-198 it does not remove influence already acquired.
    #[test]
    fn emperor_single_containment_suppresses_scan_but_preserves_influence() {
        let mut health_events = crate::game_logic::HostHealthEvents::default();
        let mut logic = GameLogic::new();
        insert_speaker_and_infantry(&mut logic);
        let mut emp = ThingTemplate::new("Tank_ChinaTankEmperor");
        emp.add_kind_of(KindOf::Vehicle)
            .add_kind_of(KindOf::Attackable)
            .set_health(1100.0);
        logic.templates.insert("Tank_ChinaTankEmperor".into(), emp);
        let mut helix = ThingTemplate::new("ChinaVehicleHelix");
        helix.add_kind_of(KindOf::Vehicle).set_health(300.0);
        logic.templates.insert("ChinaVehicleHelix".into(), helix);

        let helix_id = logic
            .create_object("ChinaVehicleHelix", Team::China, Vec3::new(0.0, 0.0, 0.0))
            .expect("helix");
        let emp_id = logic
            .create_object(
                "Tank_ChinaTankEmperor",
                Team::China,
                Vec3::new(0.0, 0.0, 0.0),
            )
            .expect("emperor");
        let unit_id = logic
            .create_object("TestInfantry", Team::China, Vec3::new(15.0, 0.0, 0.0))
            .expect("unit");
        {
            let unit = logic.host_object_mut(unit_id).unwrap();
            let _ = unit.take_damage(30.0, 0, &mut health_events);
        }

        logic.frame = 60;
        logic
            .update_owned_partition_with_effects(&mut Default::default())
            .unwrap();
        logic.update_propaganda_tower_pulse(1.0 / 30.0).unwrap();
        assert!(
            logic
                .host_object(unit_id)
                .unwrap()
                .weapon_bonus_enthusiastic,
            "uncontained Emperor scan must acquire the beneficiary"
        );
        let hp_before_contain = logic.host_object(unit_id).unwrap().health.current;

        logic.host_object_mut(emp_id).unwrap().contained_by = Some(helix_id);
        logic.update_propaganda_tower_pulse(1.0 / 30.0).unwrap();
        let unit = logic.host_object(unit_id).unwrap();
        assert!(
            unit.weapon_bonus_enthusiastic,
            "single containment suppresses scanning but must not remove influence"
        );
        assert!(
            unit.health.current > hp_before_contain,
            "existing inside-list effectLogic continues while doScan is suppressed"
        );
    }

    #[test]
    fn propaganda_allows_allied_players() {
        let mut logic = GameLogic::new();
        insert_speaker_and_infantry(&mut logic);
        let mut china = Player::new(1, Team::China, "China", true);
        china.alliance_team = 7;
        let mut usa = Player::new(2, Team::USA, "USA", false);
        usa.alliance_team = 7;
        logic.add_player(china);
        logic.add_player(usa);

        let _tower = logic
            .create_object_for_player("ChinaSpeakerTower", 1, Vec3::new(0.0, 0.0, 0.0))
            .expect("tower");
        let unit_id = logic
            .create_object_for_player("TestInfantry", 2, Vec3::new(20.0, 0.0, 0.0))
            .expect("ally");
        logic.frame = 60;
        logic
            .update_owned_partition_with_effects(&mut Default::default())
            .unwrap();
        logic.update_propaganda_tower_pulse(1.0 / 30.0).unwrap();
        assert!(
            logic
                .host_object(unit_id)
                .unwrap()
                .weapon_bonus_enthusiastic,
            "ALLOW_ALLIES must buff a co-op teammate"
        );
    }

    #[test]
    fn propaganda_skips_drone_and_unarmed_dozer_rof() {
        let mut health_events = crate::game_logic::HostHealthEvents::default();
        let mut logic = GameLogic::new();
        insert_speaker_and_infantry(&mut logic);
        let mut drone = ThingTemplate::new("AmericaScoutDrone");
        drone
            .add_kind_of(KindOf::Vehicle)
            .add_kind_of(KindOf::Drone)
            .add_kind_of(KindOf::Attackable)
            .set_health(50.0);
        logic.templates.insert("AmericaScoutDrone".into(), drone);
        let mut dozer = ThingTemplate::new("TestDozer");
        dozer
            .add_kind_of(KindOf::Vehicle)
            .add_kind_of(KindOf::Dozer)
            .add_kind_of(KindOf::Worker)
            .add_kind_of(KindOf::Score)
            .set_health(300.0);
        logic.templates.insert("TestDozer".into(), dozer);

        let _tower = logic
            .create_object("ChinaSpeakerTower", Team::China, Vec3::new(0.0, 0.0, 0.0))
            .expect("tower");
        let drone_id = logic
            .create_object("AmericaScoutDrone", Team::China, Vec3::new(10.0, 0.0, 0.0))
            .expect("drone");
        let dozer_id = logic
            .create_object("TestDozer", Team::China, Vec3::new(15.0, 0.0, 0.0))
            .expect("dozer");
        {
            let d = logic.host_object_mut(dozer_id).unwrap();
            let _ = d.take_damage(80.0, 0, &mut health_events);
        }
        let dozer_before = logic.host_object(dozer_id).unwrap().health.current;
        logic.frame = 60;
        logic
            .update_owned_partition_with_effects(&mut Default::default())
            .unwrap();
        logic.update_propaganda_tower_pulse(1.0 / 30.0).unwrap();
        assert!(
            !logic
                .host_object(drone_id)
                .unwrap()
                .weapon_bonus_enthusiastic,
            "drone without SCORE is not in the apply set"
        );
        let dozer = logic.host_object(dozer_id).unwrap();
        assert!(
            !dozer.weapon_bonus_enthusiastic,
            "unarmed dozer heals but gets no ROF flags"
        );
        assert!(dozer.health.current > dozer_before);
    }

    #[test]
    fn stealthed_propaganda_pulse_fx_hidden_from_enemies() {
        use crate::game_logic::host_propaganda::should_play_propaganda_pulse_fx;
        assert!(!should_play_propaganda_pulse_fx(
            false, true, false, false, false, false
        ));
        assert!(!should_play_propaganda_pulse_fx(
            false, false, false, true, true, false
        ));
        assert!(should_play_propaganda_pulse_fx(
            true, true, false, true, true, false
        ));
    }

    /// C++ PropagandaTowerBehavior.cpp:450-456 doFXObj on the tower object.

    /// C++ PropagandaTowerBehavior.cpp:275 getControllingPlayer()->hasUpgradeComplete.
    /// Same-faction teammate upgrade must not key SUBLIMINAL for another owner.
    #[test]
    fn propaganda_subliminal_uses_controlling_player_not_first_same_team() {
        let mut logic = GameLogic::new();
        insert_speaker_and_infantry(&mut logic);

        let mut teammate = Player::new(3, Team::China, "ChinaA", true);
        teammate.add_completed_upgrade(
            crate::game_logic::host_propaganda::UPGRADE_CHINA_SUBLIMINAL_MESSAGING,
        );
        logic.add_player(teammate);
        logic.add_player(Player::new(7, Team::China, "ChinaB", false));

        let tower_id = logic
            .create_object_for_player("ChinaSpeakerTower", 7, Vec3::new(0.0, 0.0, 0.0))
            .expect("tower");
        let unit_id = logic
            .create_object_for_player("TestInfantry", 7, Vec3::new(20.0, 0.0, 0.0))
            .expect("unit");
        assert_eq!(
            logic.objects.get(&tower_id).and_then(|o| o.owner_player_id),
            Some(7)
        );

        logic.frame = 60;
        logic
            .update_owned_partition_with_effects(&mut Default::default())
            .unwrap();
        logic.update_propaganda_tower_pulse(1.0 / 30.0).unwrap();
        {
            let unit = logic.host_object(unit_id).expect("unit");
            assert!(
                unit.weapon_bonus_enthusiastic,
                "owner without upgrade still grants base ENTHUSIASTIC"
            );
            assert!(
                !unit.weapon_bonus_subliminal,
                "teammate SubliminalMessaging must not upgrade another player's tower"
            );
        }

        // Controlling player completes the upgrade → SUBLIMINAL applies.
        if let Some(owner) = logic.get_player_mut(7) {
            owner.add_completed_upgrade(
                crate::game_logic::host_propaganda::UPGRADE_CHINA_SUBLIMINAL_MESSAGING,
            );
        }
        logic
            .update_owned_partition_with_effects(&mut Default::default())
            .unwrap();
        logic.update_propaganda_tower_pulse(1.0 / 30.0).unwrap();
        {
            let unit = logic.host_object(unit_id).expect("unit");
            assert!(
                unit.weapon_bonus_subliminal,
                "controlling player's hasUpgradeComplete must grant SUBLIMINAL"
            );
        }
    }

    /// C++ ThingTemplate.cpp:384-409 — VEHICLE/INFANTRY inherit default
    /// StealthUpdate; ImmuneToGPS (AIRCRAFT) does not. GrantStealthBehavior.cpp:170
    /// receiveGrant() then flashAsSelected.
    #[test]
    fn gps_grants_default_stealth_to_vehicle_infantry() {
        let mut logic = GameLogic::new();
        logic
            .players
            .insert(2, Player::new(2, Team::GLA, "GLA", true));

        let mut paladin = ThingTemplate::new("AmericaTankPaladin");
        paladin.add_kind_of(KindOf::Vehicle).set_health(400.0);
        paladin.stealth_update = Some(gps_module());
        logic.templates.insert("AmericaTankPaladin".into(), paladin);
        let mut ranger = ThingTemplate::new("AmericaInfantryRanger");
        ranger.add_kind_of(KindOf::Infantry).set_health(100.0);
        ranger.stealth_update = Some(gps_module());
        logic
            .templates
            .insert("AmericaInfantryRanger".into(), ranger);
        let mut pathfinder = ThingTemplate::new("AmericaInfantryPathfinder");
        pathfinder.add_kind_of(KindOf::Infantry).set_health(100.0);
        pathfinder.stealth_update = Some(gps_module());
        logic
            .templates
            .insert("AmericaInfantryPathfinder".into(), pathfinder);
        let mut raptor = ThingTemplate::new("AmericaJetRaptor");
        raptor
            .add_kind_of(KindOf::Aircraft)
            .add_kind_of(KindOf::Vehicle)
            .set_health(160.0);
        logic.templates.insert("AmericaJetRaptor".into(), raptor);

        let pal = logic
            .create_object("AmericaTankPaladin", Team::GLA, Vec3::new(5.0, 0.0, 0.0))
            .expect("paladin");
        let rng = logic
            .create_object("AmericaInfantryRanger", Team::GLA, Vec3::new(8.0, 0.0, 0.0))
            .expect("ranger");
        let pf = logic
            .create_object(
                "AmericaInfantryPathfinder",
                Team::GLA,
                Vec3::new(10.0, 0.0, 0.0),
            )
            .expect("pathfinder");
        let jet = logic
            .create_object("AmericaJetRaptor", Team::GLA, Vec3::new(6.0, 0.0, 0.0))
            .expect("raptor");
        if let Some(o) = logic.host_object_mut(pf) {
            o.innate_stealth = true;
        }

        assert!(
            logic.host_object(pal).unwrap().has_gps_stealth_module(),
            "plain Paladin inherits default StealthUpdate"
        );
        assert!(
            !logic.host_object(pal).unwrap().innate_stealth,
            "default module is not InnateStealth"
        );
        assert!(
            !logic.host_object(jet).unwrap().has_gps_stealth_module(),
            "AIRCRAFT is ImmuneToGPS even when also VEHICLE"
        );

        assert!(logic.activate_gps_scrambler(2, Vec3::ZERO, Some(pal)));
        assert!(
            logic.host_object(pal).unwrap().is_effectively_stealthed(),
            "Paladin default StealthUpdate receives receiveGrant"
        );
        assert!(
            logic.host_object(rng).unwrap().is_effectively_stealthed(),
            "Ranger default StealthUpdate receives receiveGrant"
        );
        assert!(
            logic.host_object(pf).unwrap().is_effectively_stealthed(),
            "Pathfinder innate stealth module receives receiveGrant"
        );
        assert!(
            !logic.host_object(jet).unwrap().is_effectively_stealthed(),
            "Raptor ImmuneToGPS stays visible"
        );
        assert_eq!(
            logic.host_object(pf).unwrap().selection_flash.remaining,
            crate::game_logic::host_saboteur::SABOTEUR_FLASH_DECAY_FRAMES,
            "granted Pathfinder must flashAsSelected"
        );
        assert_eq!(
            logic.host_object(pal).unwrap().selection_flash.remaining,
            crate::game_logic::host_saboteur::SABOTEUR_FLASH_DECAY_FRAMES,
            "granted Paladin must flashAsSelected"
        );
        assert_eq!(
            logic.host_object(jet).unwrap().selection_flash.remaining,
            0,
            "ungranted Raptor must not flash"
        );
        assert!(
            logic.host_object(pal).unwrap().innate_stealth,
            "receiveGrant sets CAN_STEALTH / innate_stealth"
        );
        assert!(logic.host_object(rng).unwrap().innate_stealth);
    }

    /// C++ ThingTemplate.cpp:391 KINDOF_MOB_NEXUS is ImmuneToGPS — no default
    /// StealthUpdate, so GrantStealthBehavior.cpp:170-173 skips receiveGrant.
    #[test]
    fn gps_does_not_cloak_angry_mob_nexus() {
        let mut logic = GameLogic::new();
        logic
            .players
            .insert(2, Player::new(2, Team::GLA, "GLA", true));

        let mut nexus = ThingTemplate::new("GLAInfantryAngryMobNexus");
        nexus
            .add_kind_of(KindOf::Infantry)
            .add_kind_of(KindOf::Selectable)
            .add_kind_of(KindOf::Attackable)
            .set_health(99999.0);
        logic
            .templates
            .insert("GLAInfantryAngryMobNexus".into(), nexus);
        let mut rebel = ThingTemplate::new("GLAInfantryRebel");
        rebel.add_kind_of(KindOf::Infantry).set_health(120.0);
        rebel.stealth_update = Some(gps_module());
        logic.templates.insert("GLAInfantryRebel".into(), rebel);

        let nid = logic
            .create_object(
                "GLAInfantryAngryMobNexus",
                Team::GLA,
                Vec3::new(5.0, 0.0, 0.0),
            )
            .expect("nexus");
        let rid = logic
            .create_object("GLAInfantryRebel", Team::GLA, Vec3::new(8.0, 0.0, 0.0))
            .expect("rebel");

        assert!(
            logic.host_object(nid).unwrap().is_kind_of(KindOf::MobNexus),
            "nexus spawn must stamp KINDOF_MOB_NEXUS"
        );
        assert!(
            !logic.host_object(nid).unwrap().has_gps_stealth_module(),
            "MOB_NEXUS ImmuneToGPS strips default StealthUpdate"
        );
        assert!(
            logic.host_object(rid).unwrap().has_gps_stealth_module(),
            "plain Rebel still inherits default StealthUpdate"
        );

        assert!(logic.activate_gps_scrambler(2, Vec3::ZERO, Some(nid)));
        assert!(
            !logic.host_object(nid).unwrap().is_effectively_stealthed(),
            "Angry Mob nexus must stay visible under GPS Scrambler"
        );
        assert!(
            logic.host_object(rid).unwrap().is_effectively_stealthed(),
            "nearby Rebel still receives GPS grant"
        );
        assert_eq!(
            logic.host_object(nid).unwrap().selection_flash.remaining,
            0,
            "ungranted nexus must not flashAsSelected"
        );
    }

    /// C++ StealthUpdate.cpp:184-185 receiveGrant skips only canDisguise()
    /// (Bomb Truck). Hijacker InnateStealth must receive GPS grant immediately.
    #[test]
    fn gps_recloaks_destalthed_hijacker() {
        let mut logic = GameLogic::new();
        logic
            .players
            .insert(2, Player::new(2, Team::GLA, "GLA", true));

        let mut hijacker = ThingTemplate::new("GLAInfantryHijacker");
        hijacker.add_kind_of(KindOf::Infantry).set_health(120.0);
        hijacker.stealth_update = Some(crate::game_logic::object::StealthUpdateData {
            stealth_delay_frames: 75,
            ..Default::default()
        });
        logic
            .templates
            .insert("GLAInfantryHijacker".into(), hijacker);

        let hid = logic
            .create_object("GLAInfantryHijacker", Team::GLA, Vec3::new(5.0, 0.0, 0.0))
            .expect("hijacker");
        {
            let h = logic.host_object_mut(hid).expect("hijacker mut");
            assert!(h.innate_stealth, "authored InnateStealth sets CAN_STEALTH");
            h.set_status_stealthed(false);
            h.stealth_update.allowed_frame = 75;
        }

        assert!(
            logic.host_object(hid).unwrap().has_gps_stealth_module(),
            "Hijacker authored StealthUpdate qualifies for receiveGrant"
        );

        assert!(logic.activate_gps_scrambler(2, Vec3::ZERO, Some(hid)));
        assert!(
            logic.host_object(hid).unwrap().is_effectively_stealthed(),
            "GPS must recloak a destalthed Hijacker"
        );
        assert_eq!(
            logic.host_object(hid).unwrap().selection_flash.remaining,
            crate::game_logic::host_saboteur::SABOTEUR_FLASH_DECAY_FRAMES,
            "granted Hijacker must flashAsSelected"
        );
    }

    /// C++ GrantStealthBehavior ALLOW_ALLIES — mixed-faction coop teammate.
    #[test]
    fn gps_grants_allied_other_faction_not_same_faction_enemy() {
        let mut logic = GameLogic::new();
        let mut gla = Player::new(2, Team::GLA, "GLA", true);
        gla.alliance_team = 7;
        logic.players.insert(2, gla);
        let mut usa = Player::new(0, Team::USA, "USA", false);
        usa.alliance_team = 7;
        logic.players.insert(0, usa);
        let mut china = Player::new(1, Team::China, "China", false);
        china.alliance_team = 9;
        logic.players.insert(1, china);

        let mut scorp = ThingTemplate::new("GLATankScorpion");
        scorp.add_kind_of(KindOf::Vehicle).set_health(400.0);
        scorp.stealth_update = Some(gps_module());
        logic.templates.insert("GLATankScorpion".into(), scorp);
        let mut crusader = ThingTemplate::new("AmericaTankCrusader");
        crusader.add_kind_of(KindOf::Vehicle).set_health(400.0);
        crusader.stealth_update = Some(gps_module());
        logic
            .templates
            .insert("AmericaTankCrusader".into(), crusader);
        let mut battlemaster = ThingTemplate::new("ChinaTankBattleMaster");
        battlemaster.add_kind_of(KindOf::Vehicle).set_health(400.0);
        battlemaster.stealth_update = Some(gps_module());
        logic
            .templates
            .insert("ChinaTankBattleMaster".into(), battlemaster);

        let caster = logic
            .create_object("GLATankScorpion", Team::GLA, Vec3::new(0.0, 0.0, 0.0))
            .expect("caster");
        let ally = logic
            .create_object("AmericaTankCrusader", Team::USA, Vec3::new(8.0, 0.0, 0.0))
            .expect("ally");
        let enemy = logic
            .create_object(
                "ChinaTankBattleMaster",
                Team::China,
                Vec3::new(10.0, 0.0, 0.0),
            )
            .expect("enemy");
        for id in [caster, ally, enemy] {
            if let Some(o) = logic.host_object_mut(id) {
                o.innate_stealth = true;
            }
        }
        if let Some(o) = logic.host_object_mut(caster) {
            o.owner_player_id = Some(2);
        }
        if let Some(o) = logic.host_object_mut(ally) {
            o.owner_player_id = Some(0);
        }
        if let Some(o) = logic.host_object_mut(enemy) {
            o.owner_player_id = Some(1);
        }

        assert!(logic.activate_gps_scrambler(2, Vec3::ZERO, Some(caster)));
        assert!(
            logic.host_object(ally).unwrap().is_effectively_stealthed(),
            "allied USA tank must receive GPS grant"
        );
        assert!(
            !logic.host_object(enemy).unwrap().is_effectively_stealthed(),
            "enemy China tank must not receive GPS grant"
        );
        assert_eq!(
            logic.host_object(ally).unwrap().selection_flash.remaining,
            crate::game_logic::host_saboteur::SABOTEUR_FLASH_DECAY_FRAMES,
            "C++ grantStealthToObject flashes granted units"
        );
        assert_eq!(
            logic.host_object(enemy).unwrap().selection_flash.remaining,
            0,
            "ungranted enemy must not flashAsSelected"
        );
    }


    /// C++ MicrowaveTankBuildingDisabler: 1000 HP building needs many 50 pulses.
    #[test]
    fn microwave_building_subdual_accumulates_not_instant() {
        use crate::game_logic::host_microwave::HOST_MICROWAVE_DELAY_FRAMES;

        let mut logic = GameLogic::new();
        let mut mw_tpl = ThingTemplate::new("AmericaTankMicrowave");
        mw_tpl
            .add_kind_of(KindOf::Vehicle)
            .add_kind_of(KindOf::Selectable)
            .set_health(300.0);
        logic
            .templates
            .insert("AmericaTankMicrowave".to_string(), mw_tpl);
        let mut b_tpl = ThingTemplate::new("ChinaWarFactory");
        b_tpl
            .add_kind_of(KindOf::Structure)
            .add_kind_of(KindOf::Selectable)
            .set_health(1000.0);
        logic.templates.insert("ChinaWarFactory".to_string(), b_tpl);

        let mw = logic
            .create_object("AmericaTankMicrowave", Team::USA, Vec3::new(0.0, 0.0, 0.0))
            .unwrap();
        let bldg = logic
            .create_object("ChinaWarFactory", Team::China, Vec3::new(50.0, 0.0, 0.0))
            .unwrap();
        {
            let o = logic.host_object_mut(mw).unwrap();
            o.status.attacking = true;
            o.target = Some(bldg);
        }
        {
            let b = logic.host_object_mut(bldg).unwrap();
            b.object_type = ObjectType::Building;
        }
        logic.frame = 0;
        logic.update_microwave_disable().unwrap();
        let after_one = logic.host_object(bldg).unwrap();
        assert!(
            !after_one.is_subdued_disabled(),
            "one 50 pulse must not disable a 1000 HP factory"
        );
        assert!(after_one.subdual_damage > 0.0);
        assert!((after_one.health.current - 1000.0).abs() < 1e-3);

        for i in 1..24 {
            logic.frame = i * HOST_MICROWAVE_DELAY_FRAMES;
            logic.update_microwave_disable().unwrap();
        }
        assert!(
            logic.host_object(bldg).unwrap().is_subdued_disabled(),
            "factory disables after subdual >= maxHealth"
        );
    }

    /// C++ Damage.h:63 MICROWAVE through TankArmor 0% — tanks do not cook.
    #[test]
    fn microwave_emitter_does_not_cook_tanks() {
        use crate::game_logic::host_microwave::{
            HOST_MICROWAVE_EMITTER_DAMAGE, HOST_MICROWAVE_EMITTER_DELAY_FRAMES,
        };

        let mut logic = GameLogic::new();
        // C++ relationships come from controlling players; the emitter and its
        // victims must bind owners for the ENEMIES relationship gate.
        logic.players.insert(
            0,
            crate::game_logic::Player::new(0, crate::game_logic::Team::USA, "USA", true),
        );
        logic.players.insert(
            1,
            crate::game_logic::Player::new(1, crate::game_logic::Team::China, "China", false),
        );
        // C++ game setup stamps player-vs-player relations at game start
        // (Player::setPlayerRelationship for each enemy pair); the residual
        // default without an override is NEUTRAL (Player.cpp:542-572
        // getRelationship).  Without the stamp the emitter gate reads the
        // victim as a neutral.
        logic
            .players
            .get_mut(&0)
            .unwrap()
            .set_map_relationship(1, Relationship::Enemies);
        logic
            .players
            .get_mut(&1)
            .unwrap()
            .set_map_relationship(0, Relationship::Enemies);
        let mut mw_tpl = ThingTemplate::new("AmericaTankMicrowave");
        mw_tpl
            .add_kind_of(KindOf::Vehicle)
            .add_kind_of(KindOf::Selectable)
            .set_health(300.0);
        logic
            .templates
            .insert("AmericaTankMicrowave".to_string(), mw_tpl);
        let mut tank_tpl = ThingTemplate::new("AmericaTankCrusader");
        tank_tpl
            .add_kind_of(KindOf::Vehicle)
            .add_kind_of(KindOf::Selectable)
            .set_health(400.0);
        logic
            .templates
            .insert("AmericaTankCrusader".to_string(), tank_tpl);
        let mut inf_tpl = ThingTemplate::new("ChinaInfantryRedguard");
        inf_tpl
            .add_kind_of(KindOf::Infantry)
            .add_kind_of(KindOf::Selectable)
            .set_health(100.0);
        logic
            .templates
            .insert("ChinaInfantryRedguard".to_string(), inf_tpl);

        let _mw = logic
            .create_object_for_player("AmericaTankMicrowave", 0, Vec3::new(0.0, 0.0, 0.0))
            .unwrap();
        let tank = logic
            .create_object_for_player("AmericaTankCrusader", 1, Vec3::new(40.0, 0.0, 0.0))
            .unwrap();
        let inf = logic
            .create_object_for_player("ChinaInfantryRedguard", 1, Vec3::new(30.0, 0.0, 0.0))
            .unwrap();
        logic.frame = HOST_MICROWAVE_EMITTER_DELAY_FRAMES;
        let tank_hp = logic.host_object(tank).unwrap().health.current;
        let inf_hp = logic.host_object(inf).unwrap().health.current;
        logic.update_microwave_emitter_field().unwrap();
        assert!(
            (logic.host_object(tank).unwrap().health.current - tank_hp).abs() < 1e-3,
            "TankArmor MICROWAVE 0% — crusader must not take Unresistable cook"
        );
        let inf_after = logic.host_object(inf).unwrap().health.current;
        assert!(
            (inf_hp - inf_after - HOST_MICROWAVE_EMITTER_DAMAGE).abs() < 0.1,
            "HumanArmor MICROWAVE 100% — infantry take 8"
        );
    }

    /// C++ MicrowaveTankEmitterWeapon RadiusDamageAffects ENEMIES NOT_AIRBORNE.
    #[test]
    fn microwave_emitter_does_not_cook_neutrals() {
        use crate::game_logic::host_microwave::{
            HOST_MICROWAVE_EMITTER_DAMAGE, HOST_MICROWAVE_EMITTER_DELAY_FRAMES,
        };

        let mut logic = GameLogic::new();
        // C++ relationships come from controlling players; the emitter and the
        // enemy bind owners for the ENEMIES gate, the civilian stays neutral.
        logic.players.insert(
            0,
            crate::game_logic::Player::new(0, crate::game_logic::Team::USA, "USA", true),
        );
        logic.players.insert(
            1,
            crate::game_logic::Player::new(1, crate::game_logic::Team::China, "China", false),
        );
        // C++ game setup stamps player-vs-player relations at game start
        // (Player::setPlayerRelationship per enemy pair); the residual
        // default without an override is NEUTRAL (Player.cpp:542-572).
        logic
            .players
            .get_mut(&0)
            .unwrap()
            .set_map_relationship(1, Relationship::Enemies);
        logic
            .players
            .get_mut(&1)
            .unwrap()
            .set_map_relationship(0, Relationship::Enemies);
        let mut mw_tpl = ThingTemplate::new("AmericaTankMicrowave");
        mw_tpl
            .add_kind_of(KindOf::Vehicle)
            .add_kind_of(KindOf::Selectable)
            .set_health(300.0);
        logic
            .templates
            .insert("AmericaTankMicrowave".to_string(), mw_tpl);
        let mut civ_tpl = ThingTemplate::new("CivilianInfantry");
        civ_tpl
            .add_kind_of(KindOf::Infantry)
            .add_kind_of(KindOf::Selectable)
            .set_health(50.0);
        logic
            .templates
            .insert("CivilianInfantry".to_string(), civ_tpl);
        let mut enemy_tpl = ThingTemplate::new("ChinaInfantryRedguard");
        enemy_tpl
            .add_kind_of(KindOf::Infantry)
            .add_kind_of(KindOf::Selectable)
            .set_health(100.0);
        logic
            .templates
            .insert("ChinaInfantryRedguard".to_string(), enemy_tpl);

        let _mw = logic
            .create_object_for_player("AmericaTankMicrowave", 0, Vec3::new(0.0, 0.0, 0.0))
            .unwrap();
        let civ = logic
            .create_object(
                "CivilianInfantry",
                crate::game_logic::Team::Neutral,
                Vec3::new(20.0, 0.0, 0.0),
            )
            .unwrap();
        let enemy = logic
            .create_object_for_player("ChinaInfantryRedguard", 1, Vec3::new(25.0, 0.0, 0.0))
            .unwrap();
        logic.frame = HOST_MICROWAVE_EMITTER_DELAY_FRAMES;
        let civ_hp = logic.host_object(civ).unwrap().health.current;
        let enemy_hp = logic.host_object(enemy).unwrap().health.current;
        logic.update_microwave_emitter_field().unwrap();
        assert!(
            (logic.host_object(civ).unwrap().health.current - civ_hp).abs() < 1e-3,
            "emitter RadiusDamageAffects ENEMIES only — neutrals must not cook"
        );
        let enemy_after = logic.host_object(enemy).unwrap().health.current;
        assert!(
            (enemy_hp - enemy_after - HOST_MICROWAVE_EMITTER_DAMAGE).abs() < 0.1,
            "enemy infantry still take MICROWAVE 8"
        );
    }

    fn admit_propaganda_fixture(logic: &mut GameLogic, object_ini: &str) {
        logic
            .admit_receiving_module_content(
                crate::assets::ReceivingObjectContent::from_sources([(
                    "propaganda-parity.ini".into(),
                    object_ini.into(),
                )])
                .unwrap(),
            )
            .unwrap();
    }

    fn propaganda_target_weapon() -> crate::game_logic::Weapon {
        crate::game_logic::Weapon {
            damage: 10.0,
            range: 100.0,
            ..Default::default()
        }
    }

    #[test]
    fn propaganda_constructor_scan_waits_for_delay_from_frame_zero() {
        // PropagandaTowerBehavior.cpp:104 zeroes m_lastScanFrame and
        // update():194 scans only when now - m_lastScanFrame >= scanDelay.
        // Therefore a tower present from frame zero has no frame-one pulse.
        let mut logic = GameLogic::new();
        admit_propaganda_fixture(
            &mut logic,
            "Object ChinaSpeakerTower\nKindOf = STRUCTURE SELECTABLE\n\
             Body = ActiveBody BodyTag\nMaxHealth = 300\nInitialHealth = 300\nEnd\n\
             Behavior = PropagandaTowerBehavior Tower\nRadius = 150\n\
             DelayBetweenUpdates = 2000\nHealPercentEachSecond = 2%\n\
             UpgradedHealPercentEachSecond = 4%\nEnd\nEnd\n\
             Object TestInfantry\nKindOf = INFANTRY SCORE CAN_ATTACK\n\
             Body = ActiveBody BodyTag\nMaxHealth = 100\nInitialHealth = 100\nEnd\nEnd\n",
        );
        logic
            .create_object("ChinaSpeakerTower", Team::China, Vec3::ZERO)
            .unwrap();
        let target = logic
            .create_object("TestInfantry", Team::China, Vec3::new(20.0, 0.0, 0.0))
            .unwrap();
        crate::fixture_content::arm_with_stats(
            logic.host_object_mut(target).unwrap(),
            propaganda_target_weapon(),
        );
        logic.host_object_mut(target).unwrap().health.current = 50.0;
        logic
            .update_owned_partition_with_effects(&mut Default::default())
            .unwrap();

        logic.frame = 59;
        logic.update_propaganda_tower_pulse(1.0 / 30.0).unwrap();
        assert!(!logic.host_object(target).unwrap().weapon_bonus_enthusiastic);
        assert_eq!(logic.host_object(target).unwrap().health.current, 50.0);

        logic.frame = 60;
        logic.update_propaganda_tower_pulse(1.0 / 30.0).unwrap();
        assert!(logic.host_object(target).unwrap().weapon_bonus_enthusiastic);
        assert!(logic.host_object(target).unwrap().health.current > 50.0);
    }

    #[test]
    fn propaganda_authored_module_data_controls_radius_delay_and_heal() {
        // buildFieldParse lines 79-86 are per-module data, not speaker-tower
        // constants: this fixture intentionally differs from retail 150/60/2%.
        let mut logic = GameLogic::new();
        admit_propaganda_fixture(
            &mut logic,
            "Object CustomSpeaker\nKindOf = STRUCTURE SELECTABLE\n\
             Body = ActiveBody BodyTag\nMaxHealth = 300\nInitialHealth = 300\nEnd\n\
             Behavior = PropagandaTowerBehavior Tower\nRadius = 80\n\
             DelayBetweenUpdates = 900\nHealPercentEachSecond = 3%\n\
             UpgradedHealPercentEachSecond = 6%\nEnd\nEnd\n\
             Object TestInfantry\nKindOf = INFANTRY SCORE CAN_ATTACK\n\
             Body = ActiveBody BodyTag\nMaxHealth = 100\nInitialHealth = 100\nEnd\nEnd\n",
        );
        logic
            .create_object("CustomSpeaker", Team::China, Vec3::ZERO)
            .unwrap();
        let target = logic
            .create_object("TestInfantry", Team::China, Vec3::new(100.0, 0.0, 0.0))
            .unwrap();
        crate::fixture_content::arm_with_stats(
            logic.host_object_mut(target).unwrap(),
            propaganda_target_weapon(),
        );
        logic.host_object_mut(target).unwrap().health.current = 50.0;
        logic
            .update_owned_partition_with_effects(&mut Default::default())
            .unwrap();

        // 900ms -> 27 logic frames. At frame 26 there has been no first scan;
        // at frame 27 the target at x=100 is outside authored radius 80 even
        // though it would be inside the legacy speaker residual radius 150.
        logic.frame = 26;
        logic.update_propaganda_tower_pulse(1.0 / 30.0).unwrap();
        assert!(!logic.host_object(target).unwrap().weapon_bonus_enthusiastic);
        logic.frame = 27;
        logic.update_propaganda_tower_pulse(1.0 / 30.0).unwrap();
        assert!(!logic.host_object(target).unwrap().weapon_bonus_enthusiastic);

        {
            let (unit, partition_unit) = logic.host_object_and_partition_mut(target).unwrap();
            unit.set_position_with_partition_owner(
                Vec3::new(70.0, 0.0, 0.0),
                0,
                &mut Default::default(),
                partition_unit,
            );
        }
        logic
            .update_owned_partition_with_effects(&mut Default::default())
            .unwrap();
        logic.frame = 53;
        logic.update_propaganda_tower_pulse(1.0 / 30.0).unwrap();
        assert!(
            !logic.host_object(target).unwrap().weapon_bonus_enthusiastic,
            "entry still waits for the next 27-frame scan"
        );
        logic.frame = 54;
        logic.update_propaganda_tower_pulse(1.0 / 30.0).unwrap();
        let after = logic.host_object(target).unwrap().health.current;
        assert!(logic.host_object(target).unwrap().weapon_bonus_enthusiastic);
        assert!(
            (after - 50.1).abs() < 0.002,
            "one frame at 3%/sec of 100 HP must heal 0.1, got {after}"
        );
    }

    #[test]
    fn propaganda_scan_does_not_reject_under_construction_beneficiary() {
        // The C++ scan filter has alliance/alive/map/structure/self tests only
        // (PropagandaTowerBehavior.cpp:480-502); UNDER_CONSTRUCTION is absent.
        let mut logic = GameLogic::new();
        admit_propaganda_fixture(
            &mut logic,
            "Object ChinaSpeakerTower\nKindOf = STRUCTURE SELECTABLE\n\
             Body = ActiveBody BodyTag\nMaxHealth = 300\nInitialHealth = 300\nEnd\n\
             Behavior = PropagandaTowerBehavior Tower\nRadius = 150\n\
             DelayBetweenUpdates = 2000\nHealPercentEachSecond = 2%\nEnd\nEnd\n\
             Object TestInfantry\nKindOf = INFANTRY SCORE CAN_ATTACK\n\
             Body = ActiveBody BodyTag\nMaxHealth = 100\nInitialHealth = 100\nEnd\nEnd\n",
        );
        logic
            .create_object("ChinaSpeakerTower", Team::China, Vec3::ZERO)
            .unwrap();
        let target = logic
            .create_object("TestInfantry", Team::China, Vec3::new(20.0, 0.0, 0.0))
            .unwrap();
        crate::fixture_content::arm_with_stats(
            logic.host_object_mut(target).unwrap(),
            propaganda_target_weapon(),
        );
        {
            let unit = logic.host_object_mut(target).unwrap();
            unit.health.current = 50.0;
            unit.status.under_construction = true;
        }
        logic
            .update_owned_partition_with_effects(&mut Default::default())
            .unwrap();
        logic.frame = 60;
        logic.update_propaganda_tower_pulse(1.0 / 30.0).unwrap();
        assert!(logic.host_object(target).unwrap().weapon_bonus_enthusiastic);
        assert!(logic.host_object(target).unwrap().health.current > 50.0);
    }

    #[test]
    fn propaganda_scan_requires_same_off_map_status() {
        // PartitionFilterSameMapStatus is part of doScan's filter chain
        // (PropagandaTowerBehavior.cpp:460-468).
        let mut logic = GameLogic::new();
        admit_propaganda_fixture(
            &mut logic,
            "Object ChinaSpeakerTower
KindOf = STRUCTURE SELECTABLE
             Body = ActiveBody BodyTag
MaxHealth = 300
InitialHealth = 300
End
             Behavior = PropagandaTowerBehavior Tower
Radius = 150
             DelayBetweenUpdates = 2000
HealPercentEachSecond = 2%
End
End
             Object TestInfantry
KindOf = INFANTRY SCORE CAN_ATTACK
             Body = ActiveBody BodyTag
MaxHealth = 100
InitialHealth = 100
End
End
",
        );
        logic
            .create_object("ChinaSpeakerTower", Team::China, Vec3::ZERO)
            .unwrap();
        let target = logic
            .create_object("TestInfantry", Team::China, Vec3::new(20.0, 0.0, 0.0))
            .unwrap();
        crate::fixture_content::arm_with_stats(
            logic.host_object_mut(target).unwrap(),
            propaganda_target_weapon(),
        );
        {
            let unit = logic.host_object_mut(target).unwrap();
            unit.health.current = 50.0;
            unit.status.off_map = true;
        }
        logic
            .update_owned_partition_with_effects(&mut Default::default())
            .unwrap();
        logic.frame = 60;
        logic.update_propaganda_tower_pulse(1.0 / 30.0).unwrap();
        assert!(!logic.host_object(target).unwrap().weapon_bonus_enthusiastic);
        assert_eq!(logic.host_object(target).unwrap().health.current, 50.0);
    }

    #[test]
    fn propaganda_authored_affects_self_buffs_and_heals_source() {
        // Emperor's retail innate module authors AffectsSelf = Yes. C++ does
        // not derive that bit from OverlordContain or vehicle shape.
        let mut logic = GameLogic::new();
        admit_propaganda_fixture(
            &mut logic,
            "Object SelfSpeaker\nKindOf = VEHICLE SCORE CAN_ATTACK SELECTABLE\n\
             Body = ActiveBody BodyTag\nMaxHealth = 100\nInitialHealth = 100\nEnd\n\
             Behavior = PropagandaTowerBehavior Tower\nRadius = 20\n\
             DelayBetweenUpdates = 1000\nHealPercentEachSecond = 1%\n\
             AffectsSelf = Yes\nEnd\nEnd\n",
        );
        let source = logic
            .create_object("SelfSpeaker", Team::China, Vec3::ZERO)
            .unwrap();
        crate::fixture_content::arm_with_stats(
            logic.host_object_mut(source).unwrap(),
            propaganda_target_weapon(),
        );
        logic.host_object_mut(source).unwrap().health.current = 50.0;
        logic
            .update_owned_partition_with_effects(&mut Default::default())
            .unwrap();
        logic.frame = 30;
        logic.update_propaganda_tower_pulse(1.0 / 30.0).unwrap();
        assert!(logic.host_object(source).unwrap().weapon_bonus_enthusiastic);
        assert!(
            logic.host_object(source).unwrap().health.current > 50.0,
            "AffectsSelf source must receive its own heal"
        );
    }
}
