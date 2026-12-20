//! Microwave Tank building subdual beam and emitter field.
use super::*;

impl GameLogic {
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
}
